//! Read-only, loopback-only media leases. WebKit sees neither paths nor Hub keys.
use futures_util::stream;
use http_body_util::{combinators::UnsyncBoxBody, BodyExt, Empty, StreamBody};
use hyper::{
    body::{Bytes, Frame, Incoming},
    header::{self, HeaderValue},
    server::conn::http1,
    service::service_fn,
    Method, Request, Response, StatusCode,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use std::{
    collections::HashMap, convert::Infallible, io, net::Ipv4Addr, sync::Arc, time::Duration,
};
use tokio::{net::TcpListener, sync::Semaphore};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;
use zeroize::Zeroizing;

type Body = UnsyncBoxBody<Bytes, io::Error>;
const MAX_LEASES: usize = 192;
const MAX_BYTES: u64 = 512 * 1024 * 1024;
const HEADER_TIMEOUT: Duration = Duration::from_secs(15);

pub(super) fn supported_type(mime: &str) -> bool {
    matches!(
        mime,
        "image/jpeg" | "image/png" | "image/webp" | "image/gif" | "video/mp4"
    )
}

pub(super) struct Target {
    pub client: reqwest::Client,
    pub key: Zeroizing<String>,
    pub url: reqwest::Url,
    pub content_type: String,
    pub length: u64,
    pub etag: String,
}

impl Target {
    pub fn path(mut base: reqwest::Url, account: &str, asset: &str) -> Option<reqwest::Url> {
        if base.scheme() != "http" || base.host_str() != Some("127.0.0.1") {
            return None;
        }
        for id in [account, asset] {
            if id.is_empty()
                || id.len() > 4096
                || matches!(id, "." | "..")
                || id.chars().any(char::is_control)
            {
                return None;
            }
        }
        base.path_segments_mut()
            .ok()?
            .clear()
            .extend(["v1", "accounts", account, "media", asset, "content"]);
        Some(base)
    }

    async fn get(&self, method: Method, range: Option<&HeaderValue>) -> Option<reqwest::Response> {
        let request = self
            .client
            .request(method, self.url.clone())
            .bearer_auth(self.key.as_str());
        let request = if let Some(range) = range {
            request.header(header::RANGE, range)
        } else {
            request
        };
        tokio::time::timeout(HEADER_TIMEOUT, request.send())
            .await
            .ok()?
            .ok()
    }

    fn usable(&self, response: &reqwest::Response, asked: Option<&HeaderValue>) -> bool {
        let headers = response.headers();
        let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
        if text(header::CONTENT_TYPE) != Some(self.content_type.as_str())
            || text(header::ETAG) != Some(self.etag.as_str())
            || headers.contains_key(header::CONTENT_ENCODING)
        {
            return false;
        }
        let length = text(header::CONTENT_LENGTH).and_then(|s| s.parse::<u64>().ok());
        match (response.status(), asked) {
            (StatusCode::OK, None) => length == Some(self.length),
            (StatusCode::PARTIAL_CONTENT, Some(asked)) => {
                let requested = asked
                    .to_str()
                    .ok()
                    .and_then(|v| resolved_range(v, self.length));
                let given = text(header::CONTENT_RANGE).and_then(|v| {
                    let (bounds, total) = v.strip_prefix("bytes ")?.split_once('/')?;
                    let (start, end) = bounds.split_once('-')?;
                    (total.parse::<u64>().ok()? == self.length)
                        .then_some((start.parse::<u64>().ok()?, end.parse::<u64>().ok()?))
                });
                requested.is_some()
                    && given == requested
                    && given.is_some_and(|(start, end)| length == Some(end - start + 1))
            }
            _ => false,
        }
    }

    pub async fn probe(&self) -> bool {
        if !(1..=MAX_BYTES).contains(&self.length) || !supported_type(&self.content_type) {
            return false;
        }
        let range = HeaderValue::from_static("bytes=0-0");
        self.get(Method::GET, Some(&range))
            .await
            .is_some_and(|response| self.usable(&response, Some(&range)))
    }
}

fn resolved_range(value: &str, total: u64) -> Option<(u64, u64)> {
    if value.len() > 80 || total == 0 {
        return None;
    }
    let (start, end) = value.strip_prefix("bytes=")?.split_once('-')?;
    fn number(value: &str) -> Option<u64> {
        (!value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()))
            .then(|| value.parse().ok())
            .flatten()
    }
    if start.is_empty() {
        let size = number(end)?;
        return (size > 0).then_some((total.saturating_sub(size), total - 1));
    }
    let start = number(start)?;
    let end = if end.is_empty() {
        total - 1
    } else {
        number(end)?.min(total - 1)
    };
    (start <= end).then_some((start, end))
}

struct Entry {
    target: Target,
    cancel: CancellationToken,
}

type Entries = std::sync::Mutex<HashMap<Uuid, Arc<Entry>>>;

pub(super) struct Proxy {
    authority: String,
    entries: Arc<Entries>,
    task: tokio::task::JoinHandle<()>,
}

impl Proxy {
    pub async fn start() -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let authority = listener.local_addr()?.to_string();
        let address = Arc::<str>::from(authority.as_str());
        let entries = Arc::new(Entries::default());
        let state = entries.clone();
        let task = tokio::spawn(async move {
            let capacity = Arc::new(Semaphore::new(48));
            while let Ok((socket, peer)) = listener.accept().await {
                if !peer.ip().is_loopback() {
                    continue;
                }
                let Ok(slot) = capacity.clone().try_acquire_owned() else {
                    continue;
                };
                let (state, address) = (state.clone(), address.clone());
                tokio::spawn(async move {
                    let _slot = slot;
                    let service = service_fn(move |request| {
                        let (state, address) = (state.clone(), address.clone());
                        async move { Ok::<_, Infallible>(serve(&state, &address, request).await) }
                    });
                    let _ = http1::Builder::new()
                        .timer(TokioTimer::new())
                        .header_read_timeout(Duration::from_secs(5))
                        .max_headers(32)
                        .max_buf_size(16 * 1024)
                        .serve_connection(TokioIo::new(socket), service)
                        .await;
                });
            }
        });
        Ok(Self {
            authority,
            entries,
            task,
        })
    }

    pub fn issue(&self, target: Target) -> Option<(Uuid, String)> {
        let mut entries = self.entries.lock().ok()?;
        if entries.len() >= MAX_LEASES {
            return None;
        }
        let id = Uuid::new_v4();
        entries.insert(
            id,
            Arc::new(Entry {
                target,
                cancel: CancellationToken::new(),
            }),
        );
        Some((id, format!("http://{}/preview/{id}", self.authority)))
    }

    pub fn revoke(&self, id: Uuid) {
        if let Ok(mut entries) = self.entries.lock() {
            if let Some(entry) = entries.remove(&id) {
                entry.cancel.cancel();
            }
        }
    }

    pub fn revoke_all(&self) {
        if let Ok(mut entries) = self.entries.lock() {
            for (_, entry) in entries.drain() {
                entry.cancel.cancel();
            }
        }
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.revoke_all();
        self.task.abort();
    }
}

fn empty() -> Body {
    Empty::<Bytes>::new()
        .map_err(|never| match never {})
        .boxed_unsync()
}

fn answer(status: StatusCode) -> hyper::http::response::Builder {
    Response::builder()
        .status(status)
        .header(header::CACHE_CONTROL, "private, no-store")
        .header("x-content-type-options", "nosniff")
        .header("referrer-policy", "no-referrer")
}

fn error(status: StatusCode) -> Response<Body> {
    answer(status).body(empty()).expect("static response")
}

async fn serve(entries: &Entries, authority: &str, request: Request<Incoming>) -> Response<Body> {
    if request
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        != Some(authority)
        || request.uri().authority().is_some()
        || request.uri().query().is_some()
    {
        return error(StatusCode::NOT_FOUND);
    }
    if !matches!(*request.method(), Method::GET | Method::HEAD) {
        return error(StatusCode::METHOD_NOT_ALLOWED);
    }
    if request.headers().contains_key(header::TRANSFER_ENCODING)
        || request
            .headers()
            .get(header::CONTENT_LENGTH)
            .is_some_and(|v| v != "0")
    {
        return error(StatusCode::BAD_REQUEST);
    }
    let entry = request
        .uri()
        .path()
        .strip_prefix("/preview/")
        .and_then(|text| Uuid::parse_str(text).ok())
        .and_then(|id| entries.lock().ok()?.get(&id).cloned());
    let Some(entry) = entry else {
        return error(StatusCode::NOT_FOUND);
    };
    let range = request.headers().get(header::RANGE);
    if range.is_some_and(|value| {
        value
            .to_str()
            .ok()
            .and_then(|v| resolved_range(v, entry.target.length))
            .is_none()
    }) || request.headers().get_all(header::RANGE).iter().count() > 1
    {
        return answer(StatusCode::RANGE_NOT_SATISFIABLE)
            .header(
                header::CONTENT_RANGE,
                format!("bytes */{}", entry.target.length),
            )
            .body(empty())
            .expect("valid range response");
    }
    let upstream = tokio::select! {
        biased;
        _ = entry.cancel.cancelled() => return error(StatusCode::NOT_FOUND),
        response = entry.target.get(request.method().clone(), range) => response,
    };
    let Some(upstream) = upstream else {
        return error(StatusCode::BAD_GATEWAY);
    };
    if !entry.target.usable(&upstream, range) {
        return error(StatusCode::BAD_GATEWAY);
    }
    let mut response = answer(upstream.status()).header(header::ACCEPT_RANGES, "bytes");
    for name in [
        header::CONTENT_TYPE,
        header::CONTENT_LENGTH,
        header::CONTENT_RANGE,
    ] {
        if let Some(value) = upstream.headers().get(&name) {
            response = response.header(name, value);
        }
    }
    let body = if request.method() == Method::HEAD {
        empty()
    } else {
        let cancel = entry.cancel.clone();
        StreamBody::new(stream::unfold(Some((upstream, cancel)), |state| async {
            let (mut response, cancel) = state?;
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Some((Err(io::Error::other("Media preview released")), None)),
                data = tokio::time::timeout(HEADER_TIMEOUT, response.chunk()) => match data {
                    Ok(Ok(Some(bytes))) => Some((Ok(Frame::data(bytes)), Some((response, cancel)))),
                    Ok(Ok(None)) => None,
                    _ => Some((Err(io::Error::other("Media stream interrupted")), None)),
                }
            }
        })).boxed_unsync()
    };
    response.body(body).expect("validated media headers")
}

#[cfg(test)]
mod tests {
    use super::*;
    use http_body_util::Full;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn only_local_media_content_and_single_well_formed_ranges_are_admitted() {
        assert!(Target::path("http://127.0.0.2:9/".parse().unwrap(), "a", "v").is_none());
        assert!(Target::path("http://127.0.0.1:9/".parse().unwrap(), "..", "v").is_none());
        let url = Target::path(
            "http://127.0.0.1:9/".parse().unwrap(),
            "a",
            "name?redirect=1",
        )
        .unwrap();
        assert_eq!(url.path(), "/v1/accounts/a/media/name%3Fredirect=1/content");
        assert!(url.query().is_none());
        assert_eq!(resolved_range("bytes=10-", 20), Some((10, 19)));
        assert_eq!(resolved_range("bytes=-99", 20), Some((0, 19)));
        assert_eq!(resolved_range("bytes=10-99", 20), Some((10, 19)));
        for value in [
            "bytes=20-",
            "bytes=1-0",
            "bytes=-0",
            "bytes=0-1,3-4",
            "bytes=+1-2",
        ] {
            assert!(resolved_range(value, 20).is_none(), "{value}");
        }
    }

    #[tokio::test]
    async fn credentials_stay_upstream_and_preview_range_works_until_revoked() {
        let hub = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let upstream = format!("http://{}/", hub.local_addr().unwrap());
        let requests = Arc::new(AtomicUsize::new(0));
        let counted = requests.clone();
        let fixture = tokio::spawn(async move {
            while let Ok((io, _)) = hub.accept().await {
                let counted = counted.clone();
                tokio::spawn(async move {
                    let handle = service_fn(move |request: Request<Incoming>| {
                        counted.fetch_add(1, Ordering::Relaxed);
                        async move {
                            assert_eq!(
                                request.uri().path(),
                                "/v1/accounts/fixture/media/clip/content"
                            );
                            assert_eq!(
                                request.headers()[header::AUTHORIZATION],
                                "Bearer fixture-only"
                            );
                            assert!(!request.headers().contains_key(header::COOKIE));
                            const DATA: &[u8] = b"video";
                            let mut response = Response::builder()
                                .header(header::CONTENT_TYPE, "video/mp4")
                                .header(header::ETAG, "\"verified\"")
                                .header(header::SET_COOKIE, "never-forward=1");
                            let bytes = if let Some(range) = request.headers().get(header::RANGE) {
                                let (start, end) =
                                    resolved_range(range.to_str().unwrap(), 5).unwrap();
                                response = response.status(StatusCode::PARTIAL_CONTENT).header(
                                    header::CONTENT_RANGE,
                                    format!("bytes {start}-{end}/5"),
                                );
                                &DATA[start as usize..=end as usize]
                            } else {
                                DATA
                            };
                            let body = if request.method() == Method::HEAD {
                                b""
                            } else {
                                bytes
                            };
                            Ok::<_, Infallible>(
                                response
                                    .header(header::CONTENT_LENGTH, bytes.len())
                                    .body(Full::new(Bytes::from_static(body)))
                                    .unwrap(),
                            )
                        }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(io), handle)
                        .await;
                });
            }
        });
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let proxy = Proxy::start().await.unwrap();
        let target = |etag: &str| Target {
            client: client.clone(),
            key: Zeroizing::new("fixture-only".into()),
            url: Target::path(upstream.parse().unwrap(), "fixture", "clip").unwrap(),
            content_type: "video/mp4".into(),
            length: 5,
            etag: etag.into(),
        };
        assert!(!target("\"changed\"").probe().await);
        let verified = target("\"verified\"");
        assert!(verified.probe().await);
        let (ticket, url) = proxy.issue(verified).unwrap();
        let whole = client.get(&url).send().await.unwrap();
        assert_eq!(whole.status(), StatusCode::OK);
        assert!(!whole.headers().contains_key(header::SET_COOKIE));
        assert_eq!(whole.headers()[header::CACHE_CONTROL], "private, no-store");
        assert_eq!(whole.bytes().await.unwrap(), &b"video"[..]);
        let head = client.head(&url).send().await.unwrap();
        assert_eq!(head.status(), StatusCode::OK);
        assert_eq!(head.headers()[header::CONTENT_LENGTH], "5");
        assert!(head.bytes().await.unwrap().is_empty());
        let partial = client
            .get(&url)
            .header(header::RANGE, "bytes=2-3")
            .header(header::COOKIE, "not-forwarded=1")
            .send()
            .await
            .unwrap();
        assert_eq!(partial.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(partial.headers()[header::CONTENT_RANGE], "bytes 2-3/5");
        assert_eq!(partial.bytes().await.unwrap(), &b"de"[..]);
        let count = requests.load(Ordering::Relaxed);
        assert_eq!(
            client
                .get(&url)
                .header(header::RANGE, "bytes=9-")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::RANGE_NOT_SATISFIABLE
        );
        assert_eq!(
            client.post(&url).send().await.unwrap().status(),
            StatusCode::METHOD_NOT_ALLOWED
        );
        assert_eq!(
            client
                .get(&url)
                .header(header::HOST, "other.invalid")
                .send()
                .await
                .unwrap()
                .status(),
            StatusCode::NOT_FOUND
        );
        proxy.revoke(ticket);
        assert_eq!(
            client.get(&url).send().await.unwrap().status(),
            StatusCode::NOT_FOUND
        );
        assert_eq!(requests.load(Ordering::Relaxed), count);
        fixture.abort();
    }
}
