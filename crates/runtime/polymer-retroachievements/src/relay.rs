use crate::session::{RelayEvent, SessionObserver};
use bytes::Bytes;
use dashmap::DashMap;
use http_body_util::{BodyExt, Full};
use hyper::{
    Request, Response, StatusCode,
    body::Incoming,
    header::{self, HeaderName},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::TokioIo;
use parking_lot::Mutex;
use std::{
    convert::Infallible,
    net::SocketAddr,
    sync::{Arc, OnceLock},
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const SITE: &str = "https://retroachievements.org";
const MEDIA: &str = "https://media.retroachievements.org";
const MEDIA_FOLDERS: [&str; 3] = ["Badge/", "Images/", "UserPic/"];
const DOREQUEST: &str = "dorequest.php";

struct Launch {
    observer: Mutex<SessionObserver>,
    events: UnboundedSender<RelayEvent>,
}

type Launches = Arc<DashMap<String, Arc<Launch>>>;

/// The process-wide loopback relay. It starts with the first launch that needs it.
pub struct Relay {
    address: SocketAddr,
    launches: Launches,
}

static RELAY: OnceLock<Result<Relay, String>> = OnceLock::new();

/// A launch registered with the relay. Dropping it closes the launch's address.
pub struct RelayLaunch {
    token: String,
    host: String,
    launches: Launches,
}

impl std::fmt::Debug for RelayLaunch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RelayLaunch")
            .finish_non_exhaustive()
    }
}

impl RelayLaunch {
    /// The server address to give the emulator: `http://127.0.0.1:<port>/<launch token>`.
    pub fn host(&self) -> &str {
        &self.host
    }
}

impl Drop for RelayLaunch {
    fn drop(&mut self) {
        self.launches.remove(&self.token);
    }
}

impl Relay {
    pub fn shared() -> Result<&'static Self, String> {
        RELAY
            .get_or_init(Self::start)
            .as_ref()
            .map_err(Clone::clone)
    }

    fn start() -> Result<Self, String> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
            .and_then(|listener| {
                listener.set_nonblocking(true)?;
                Ok(listener)
            })
            .map_err(|error| format!("the RetroAchievements relay could not bind: {error}"))?;
        let address = listener
            .local_addr()
            .map_err(|error| format!("the RetroAchievements relay has no address: {error}"))?;
        let launches = Launches::default();
        let server = Arc::new(Server {
            launches: launches.clone(),
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .map_err(|error| format!("the RetroAchievements relay has no client: {error}"))?,
        });
        std::thread::Builder::new()
            .name("retroachievements-relay".to_owned())
            .spawn(move || server.run(listener))
            .map_err(|error| format!("the RetroAchievements relay could not start: {error}"))?;
        Ok(Self { address, launches })
    }

    /// Registers a launch, returning its address and the events observed in its traffic.
    pub fn register(&self) -> (RelayLaunch, UnboundedReceiver<RelayEvent>) {
        let token = uuid::Uuid::new_v4().simple().to_string();
        let (events, receiver) = unbounded_channel();
        self.launches.insert(
            token.clone(),
            Arc::new(Launch {
                observer: Mutex::default(),
                events,
            }),
        );
        let launch = RelayLaunch {
            host: format!("http://{}/{token}", self.address),
            token,
            launches: self.launches.clone(),
        };
        (launch, receiver)
    }
}

struct Server {
    launches: Launches,
    client: reqwest::Client,
}

impl Server {
    fn run(self: Arc<Self>, listener: std::net::TcpListener) {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                tracing::error!(%error, "the RetroAchievements relay has no runtime");
                return;
            }
        };
        runtime.block_on(async move {
            let listener = match tokio::net::TcpListener::from_std(listener) {
                Ok(listener) => listener,
                Err(error) => {
                    tracing::error!(%error, "the RetroAchievements relay could not listen");
                    return;
                }
            };
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    continue;
                };
                let server = self.clone();
                tokio::spawn(async move {
                    let service = service_fn(move |request| {
                        let server = server.clone();
                        async move { Ok::<_, Infallible>(server.forward(request).await) }
                    });
                    let _ = http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
    }

    fn status(status: StatusCode) -> Response<Full<Bytes>> {
        let mut response = Response::new(Full::default());
        *response.status_mut() = status;
        response
    }

    fn forwarded(name: &HeaderName) -> bool {
        ![
            header::CONNECTION,
            header::HOST,
            header::CONTENT_LENGTH,
            header::TRANSFER_ENCODING,
            header::TE,
            header::TRAILER,
            header::UPGRADE,
            header::PROXY_AUTHORIZATION,
            header::PROXY_AUTHENTICATE,
        ]
        .contains(name)
            && name.as_str() != "keep-alive"
    }

    async fn forward(&self, request: Request<Incoming>) -> Response<Full<Bytes>> {
        let path = request.uri().path().trim_start_matches('/').to_owned();
        let Some((token, rest)) = path.split_once('/') else {
            return Self::status(StatusCode::NOT_FOUND);
        };
        let Some(launch) = self.launches.get(token).map(|launch| launch.clone()) else {
            return Self::status(StatusCode::NOT_FOUND);
        };
        let base = if MEDIA_FOLDERS.iter().any(|folder| rest.starts_with(folder)) {
            MEDIA
        } else {
            SITE
        };
        let query = request.uri().query().map(str::to_owned);
        let url = match &query {
            Some(query) => format!("{base}/{rest}?{query}"),
            None => format!("{base}/{rest}"),
        };
        let observed = rest == DOREQUEST;
        let (parts, body) = request.into_parts();
        let Ok(body) = body.collect().await.map(|body| body.to_bytes()) else {
            return Self::status(StatusCode::BAD_REQUEST);
        };
        let mut outbound = self.client.request(parts.method, url).body(body.clone());
        for (name, value) in &parts.headers {
            if Self::forwarded(name) && !(observed && name == header::ACCEPT_ENCODING) {
                outbound = outbound.header(name, value);
            }
        }
        let Ok(response) = outbound.send().await else {
            return Self::status(StatusCode::BAD_GATEWAY);
        };
        let status = response.status();
        let headers = response.headers().clone();
        let Ok(bytes) = response.bytes().await else {
            return Self::status(StatusCode::BAD_GATEWAY);
        };
        if observed && status.is_success() {
            let events = launch
                .observer
                .lock()
                .observe(query.as_deref(), &body, &bytes);
            for event in events {
                let _ = launch.events.send(event);
            }
        }
        let mut reply = Response::new(Full::new(bytes));
        *reply.status_mut() = status;
        for (name, value) in &headers {
            if Self::forwarded(name) {
                reply.headers_mut().append(name, value.clone());
            }
        }
        reply
    }
}
