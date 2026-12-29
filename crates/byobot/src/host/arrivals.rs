//! Requests nobody signed in to send, while they arrive. A stranger can send as many as they like a byte at a time, so
//! when too many are on their way, the one that has taken longest makes room: a person's own arrives at once.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use axum::body::{Body, Bytes};
use axum::extract::{FromRequest, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use tokio::sync::oneshot::{Receiver, Sender, channel};

use super::Host;

/// How many may be on their way at once: half of the server's connections, so the rest stay free.
const MOST: usize = super::CONNECTIONS / 2;

/// The requests on their way, oldest first. One whose sender is dropped is given up.
#[derive(Default)]
pub struct Arrivals(Mutex<VecDeque<Sender<()>>>);

impl Arrivals {
    /// What resolves if this request has to make room before it has arrived.
    fn begin(&self) -> Receiver<()> {
        let (sender, receiver) = channel();
        if let Ok(mut coming) = self.0.lock() {
            coming.retain(|c| !c.is_closed());
            if coming.len() >= MOST {
                coming.pop_front();
            }
            coming.push_back(sender);
        }
        receiver
    }
}

/// The request once all of it is here.
pub async fn arrive(State(host): State<Arc<Host>>, request: Request, next: Next) -> Response {
    let (head, body) = request.into_parts();
    let whole = Bytes::from_request(Request::from_parts(head.clone(), body), &());
    let arrived = tokio::select! {
        biased;
        arrived = whole => arrived.map_err(IntoResponse::into_response),
        _ = host.arrivals.begin() => Err(StatusCode::REQUEST_TIMEOUT.into_response()),
    };
    match arrived {
        Ok(body) => next.run(Request::from_parts(head, Body::from(body))).await,
        Err(mut refused) => {
            refused.headers_mut().insert(header::CONNECTION, HeaderValue::from_static("close"));
            refused
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_that_has_taken_longest_makes_room() {
        let arrivals = Arrivals::default();
        let mut coming: Vec<_> = (0..MOST).map(|_| arrivals.begin()).collect();
        let waits = |r: &mut Receiver<()>| r.try_recv() == Err(tokio::sync::oneshot::error::TryRecvError::Empty);
        assert!(coming.iter_mut().all(waits));
        drop(coming.pop());
        coming.push(arrivals.begin());
        assert!(coming.iter_mut().all(waits), "one that arrived left its place");
        coming.push(arrivals.begin());
        assert!(!waits(&mut coming[0]) && coming[1..].iter_mut().all(waits));
    }
}
