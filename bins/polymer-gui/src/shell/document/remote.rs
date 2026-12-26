use blitz_traits::net::{Body, Bytes, NetHandler, NetProvider, NetWaker, Request};
use data_url::DataUrl;
use parking_lot::Mutex;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Semaphore;

/// Fetches the assets of themes served from a remote root, and `data:` URLs.
pub(super) struct RemoteFetcher {
    client: reqwest::Client,
    waker: Arc<dyn NetWaker>,
    hosts: Arc<Mutex<HashMap<String, Arc<Semaphore>>>>,
}

impl RemoteFetcher {
    const USER_AGENT: &str = concat!("Polymer/", env!("CARGO_PKG_VERSION"));
    const PER_HOST: usize = 6;

    pub(super) fn new(waker: Arc<dyn NetWaker>) -> Self {
        Self {
            client: reqwest::Client::builder()
                .user_agent(Self::USER_AGENT)
                .build()
                .expect("the TLS backend is available"),
            waker,
            hosts: Arc::default(),
        }
    }

    async fn get(
        client: reqwest::Client,
        hosts: Arc<Mutex<HashMap<String, Arc<Semaphore>>>>,
        request: Request,
    ) -> Result<(String, Bytes), String> {
        if request.url.scheme() == "data" {
            let url = DataUrl::process(request.url.as_str()).map_err(|e| format!("{e:?}"))?;
            let (body, _) = url.decode_to_vec().map_err(|e| format!("{e:?}"))?;
            return Ok((request.url.to_string(), Bytes::from(body)));
        }
        let host = hosts
            .lock()
            .entry(request.url.host_str().unwrap_or_default().to_owned())
            .or_insert_with(|| Arc::new(Semaphore::new(Self::PER_HOST)))
            .clone();
        let _permit = host.acquire_owned().await.map_err(|e| e.to_string())?;
        let mut builder = client
            .request(request.method, request.url)
            .headers(request.headers);
        if let Some(content_type) = &request.content_type {
            builder = builder.header(reqwest::header::CONTENT_TYPE, content_type);
        }
        builder = match request.body {
            Body::Bytes(bytes) => builder.body(bytes),
            Body::Form(form)
                if request.content_type.as_deref() == Some("application/x-www-form-urlencoded") =>
            {
                builder.form(&form)
            }
            Body::Form(_) | Body::Empty => builder,
        };
        let response = builder.send().await.map_err(|e| e.to_string())?;
        let url = response.url().to_string();
        let status = response.status();
        if !status.is_success() {
            return Err(format!("HTTP {status} for {url}"));
        }
        let body = response.bytes().await.map_err(|e| e.to_string())?;
        Ok((url, body))
    }
}

impl NetProvider for RemoteFetcher {
    fn fetch(&self, doc_id: usize, mut request: Request, handler: Box<dyn NetHandler>) {
        let client = self.client.clone();
        let hosts = self.hosts.clone();
        let waker = self.waker.clone();
        tokio::spawn(async move {
            let requested = request.url.to_string();
            let signal = request.signal.take();
            let aborted = move || signal.as_ref().is_some_and(|signal| signal.aborted());
            let result =
                match aborted() {
                    true => Err("request aborted".to_owned()),
                    false => Self::get(client, hosts, request).await.and_then(|fetched| {
                        match aborted() {
                            true => Err("request aborted".to_owned()),
                            false => Ok(fetched),
                        }
                    }),
                };
            match result {
                Ok((url, bytes)) => handler.bytes(url, bytes),
                Err(error) => {
                    tracing::warn!(url = %requested, %error, "polymer: fetching remote asset failed");
                    handler.error(requested, error);
                }
            }
            waker.wake(doc_id);
        });
    }
}
