use std::{
    collections::VecDeque,
    convert::Infallible,
    net::SocketAddr,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

use bytes::Bytes;
use http_body_util::{BodyExt, Empty, StreamBody, combinators::BoxBody};
use hyper::{Request, Response, body::Frame, body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::rt::TokioIo;
use tokio::{net::TcpListener, task::JoinHandle};

type Body = BoxBody<Bytes, Infallible>;

#[derive(Debug, Clone, Default)]
pub(crate) struct Canned {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub chunks: Vec<(Vec<u8>, Duration)>,
    pub hang_after: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RecordedRequest {
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl RecordedRequest {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

#[derive(Default)]
struct Observed {
    requests: Vec<RecordedRequest>,
    closed_connections: usize,
}

pub(crate) struct FixtureServer {
    address: SocketAddr,
    observed: Arc<Mutex<Observed>>,
    task: JoinHandle<()>,
}

fn lock(observed: &Mutex<Observed>) -> MutexGuard<'_, Observed> {
    observed.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn body_of(canned: &Canned) -> Body {
    let state = (VecDeque::from(canned.chunks.clone()), canned.hang_after);
    let frames = futures_util::stream::unfold(state, |(mut chunks, hang_after)| async move {
        match chunks.pop_front() {
            Some((bytes, delay)) => {
                tokio::time::sleep(delay).await;
                Some((Ok::<_, Infallible>(Frame::data(Bytes::from(bytes))), (chunks, hang_after)))
            }
            None if hang_after => std::future::pending().await,
            None => None,
        }
    });
    BodyExt::boxed(StreamBody::new(frames))
}

fn response_for(canned: Option<&Canned>) -> Response<Body> {
    let Some(canned) = canned else {
        return Response::builder().status(404).body(Empty::new().boxed()).unwrap();
    };
    let mut builder = Response::builder().status(canned.status);
    for (name, value) in &canned.headers {
        builder = builder.header(name, value);
    }
    builder.body(body_of(canned)).unwrap()
}

async fn handle(
    request: Request<Incoming>, responses: Arc<Vec<Canned>>, observed: Arc<Mutex<Observed>>,
) -> Result<Response<Body>, Infallible> {
    let path = request.uri().path().to_string();
    let headers = request
        .headers()
        .iter()
        .map(|(name, value)| (name.as_str().to_string(), String::from_utf8_lossy(value.as_bytes()).into_owned()))
        .collect();
    let body = request.into_body().collect().await.map(|collected| collected.to_bytes().to_vec()).unwrap_or_default();
    let index = {
        let mut observed = lock(&observed);
        observed.requests.push(RecordedRequest { path, headers, body });
        observed.requests.len() - 1
    };
    Ok(response_for(responses.get(index)))
}

impl FixtureServer {
    pub(crate) fn start(responses: Vec<Canned>) -> FixtureServer {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let listener = TcpListener::from_std(listener).unwrap();
        let responses = Arc::new(responses);
        let observed = Arc::new(Mutex::new(Observed::default()));
        let shared = observed.clone();
        let task = tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else { return };
                let (responses, observed) = (responses.clone(), shared.clone());
                tokio::spawn(async move {
                    let served = observed.clone();
                    let service = service_fn(move |request| handle(request, responses.clone(), served.clone()));
                    let _ = http1::Builder::new().serve_connection(TokioIo::new(stream), service).await;
                    lock(&observed).closed_connections += 1;
                });
            }
        });
        FixtureServer { address, observed, task }
    }

    pub(crate) fn base_url(&self) -> String {
        format!("http://{}", self.address)
    }

    pub(crate) fn requests(&self) -> Vec<RecordedRequest> {
        lock(&self.observed).requests.clone()
    }

    pub(crate) fn closed_connections(&self) -> usize {
        lock(&self.observed).closed_connections
    }
}

impl Drop for FixtureServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}
