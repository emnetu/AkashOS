use std::sync::Arc;

use axum::{Router, routing::MethodRouter};

use crate::Services;

/// Axum does not expose its route list. Record it at registration only in tests.
#[derive(Default)]
pub(super) struct Routes {
    pub router: Router<Arc<Services>>,
    #[cfg(test)]
    paths: Vec<&'static str>,
}

impl Routes {
    pub fn route(mut self, path: &'static str, methods: MethodRouter<Arc<Services>>) -> Self {
        self.router = self.router.route(path, methods);
        #[cfg(test)]
        self.paths.push(path);
        self
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use akash_kernel::MemoryKernel;
    use axum::{
        body::Body,
        http::{Method, Request, StatusCode},
    };
    use tower::ServiceExt;

    use crate::{Surface, api};

    #[tokio::test]
    async fn every_api_route_checks_the_window_before_parsing_or_dispatching() {
        let kernel = Arc::new(MemoryKernel::new(0).unwrap());
        let app = crate::app(kernel, Surface::Bundled(&[])).unwrap();
        let paths = api::routes()
            .paths
            .into_iter()
            .filter(|path| path.starts_with("/api/"))
            .chain(["/api", "/api/unknown", "/api/enter/", "/api/health/more"]);
        for pattern in paths {
            let path = pattern
                .split('/')
                .map(|part| {
                    if part.starts_with('{') {
                        "claude"
                    } else {
                        part
                    }
                })
                .collect::<Vec<_>>()
                .join("/");
            for method in [
                Method::GET,
                Method::HEAD,
                Method::POST,
                Method::PUT,
                Method::DELETE,
                Method::PATCH,
                Method::OPTIONS,
            ] {
                let request = Request::builder()
                    .method(method.clone())
                    .uri(&path)
                    .header("host", "127.0.0.1:7777")
                    .header("content-type", "application/json")
                    .body(Body::from("{"))
                    .unwrap();
                let response = app.clone().oneshot(request).await.unwrap();
                let expected = match (pattern, &method) {
                    ("/api/health", &Method::GET | &Method::HEAD) => StatusCode::OK,
                    ("/api/enter", &Method::POST) => StatusCode::BAD_REQUEST,
                    _ => StatusCode::UNAUTHORIZED,
                };
                assert_eq!(response.status(), expected, "{method} {pattern}");
            }
        }
    }
}
