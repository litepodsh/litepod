//! Bridge the configured per-session reqwest client to Rig's HTTP interface.
use bytes::Bytes;
use futures_util::stream::try_unfold;
use rig::http_client::{
    BoxedStream, Error, HttpClientExt, LazyBody, MultipartForm, Request, Response, Result,
    StreamingResponse,
};

pub(super) struct SessionTransport(pub reqwest013::Client);

impl SessionTransport {
    fn execute(
        &self,
        request: Request<Bytes>,
    ) -> impl Future<Output = Result<Response<reqwest013::Response>>> + Send + 'static {
        let client = self.0.clone();
        async move {
            let request = reqwest013::Request::try_from(request).map_err(Error::instance)?;
            let response = client.execute(request).await.map_err(Error::instance)?;
            let status = response.status();
            let headers = response.headers().clone();
            if !status.is_success() {
                let body = response.text().await.unwrap_or_default();
                return Err(Error::non_success_with_details(status, headers, body));
            }
            let mut result = Response::new(response);
            *result.status_mut() = status;
            *result.headers_mut() = headers;
            Ok(result)
        }
    }
}

impl HttpClientExt for SessionTransport {
    fn send<T: Into<Bytes> + Send, U: From<Bytes> + Send + 'static>(
        &self,
        request: Request<T>,
    ) -> impl Future<Output = Result<Response<LazyBody<U>>>> + Send + 'static {
        let response = self.execute(request.map(Into::into));
        async move {
            Ok(response.await?.map(|body| -> LazyBody<U> {
                Box::pin(async move { body.bytes().await.map(U::from).map_err(Error::instance) })
            }))
        }
    }

    fn send_multipart<U: From<Bytes> + Send + 'static>(
        &self,
        request: Request<MultipartForm>,
    ) -> impl Future<Output = Result<Response<LazyBody<U>>>> + Send + 'static {
        let (mut parts, form) = request.into_parts();
        let (boundary, body) = form.encode();
        parts.headers.insert(
            "content-type",
            format!("multipart/form-data; boundary={boundary}")
                .parse()
                .expect("generated multipart boundary"),
        );
        self.send(Request::from_parts(parts, body))
    }

    async fn send_streaming<T: Into<Bytes> + Send>(
        &self,
        request: Request<T>,
    ) -> Result<StreamingResponse> {
        Ok(self
            .execute(request.map(Into::into))
            .await?
            .map(|body| -> BoxedStream {
                Box::pin(try_unfold(body, |mut response| async move {
                    let chunk = response.chunk().await.map_err(Error::instance)?;
                    Ok(chunk.map(|bytes| (bytes, response)))
                }))
            }))
    }
}
