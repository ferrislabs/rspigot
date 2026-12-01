use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

pub(crate) const ACCEPT_BACKOFF: Duration = Duration::from_secs(1);

pub(crate) fn accept_backoff(error: &io::Error) -> Option<Duration> {
    match error.kind() {
        io::ErrorKind::ConnectionAborted
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::ConnectionRefused
        | io::ErrorKind::Interrupted => None,
        _ => Some(ACCEPT_BACKOFF),
    }
}

pub(crate) async fn accept_loop<S, F, Fut, C>(mut accept: F, mut on_connection: C) -> !
where
    F: FnMut() -> Fut,
    Fut: Future<Output = io::Result<(S, SocketAddr)>>,
    C: FnMut(S, SocketAddr),
{
    loop {
        match accept().await {
            Ok((stream, peer)) => on_connection(stream, peer),
            Err(error) => {
                tracing::warn!(%error, "accept failed");
                if let Some(delay) = accept_backoff(&error) {
                    tokio::time::sleep(delay).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::VecDeque;

    use tokio::sync::mpsc;
    use tokio::time::Instant;

    use super::*;

    type Script = VecDeque<io::Result<((), SocketAddr)>>;

    fn peer() -> SocketAddr {
        SocketAddr::from(([127, 0, 0, 1], 25565))
    }

    fn errno(code: i32) -> io::Result<((), SocketAddr)> {
        Err(io::Error::from_raw_os_error(code))
    }

    fn kind(kind: io::ErrorKind) -> io::Result<((), SocketAddr)> {
        Err(io::Error::from(kind))
    }

    async fn elapsed_until_connection(script: Script) -> Duration {
        let queue = RefCell::new(script);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let start = Instant::now();
        let accept = || {
            let next = queue.borrow_mut().pop_front();
            async move {
                match next {
                    Some(result) => result,
                    None => std::future::pending().await,
                }
            }
        };
        let on_connection = |(): (), peer: SocketAddr| {
            tx.send(peer).unwrap();
        };
        tokio::select! {
            never = accept_loop(accept, on_connection) => never,
            received = rx.recv() => assert_eq!(received, Some(peer())),
        }
        Instant::now() - start
    }

    #[tokio::test(start_paused = true)]
    async fn aborted_connection_is_skipped_without_waiting() {
        let script = Script::from([kind(io::ErrorKind::ConnectionAborted), Ok(((), peer()))]);
        assert_eq!(elapsed_until_connection(script).await, Duration::ZERO);
    }

    #[tokio::test(start_paused = true)]
    async fn descriptor_exhaustion_waits_one_second_then_accepts() {
        let queue = RefCell::new(Script::from([errno(24), Ok(((), peer()))]));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let start = Instant::now();
        let accept = || {
            let next = queue.borrow_mut().pop_front();
            async move {
                match next {
                    Some(result) => result,
                    None => std::future::pending().await,
                }
            }
        };
        let handle = |(): (), peer: SocketAddr| {
            tx.send(peer).unwrap();
        };
        let loop_future = accept_loop(accept, handle);
        tokio::pin!(loop_future);
        tokio::select! {
            never = &mut loop_future => never,
            () = tokio::time::sleep(Duration::from_millis(999)) => {}
        }
        assert!(rx.try_recv().is_err());
        tokio::select! {
            never = &mut loop_future => never,
            received = rx.recv() => assert_eq!(received, Some(peer())),
        }
        assert_eq!(Instant::now() - start, ACCEPT_BACKOFF);
    }

    #[tokio::test(start_paused = true)]
    async fn enfile_then_reset_pauses_once() {
        let script = Script::from([
            errno(23),
            kind(io::ErrorKind::ConnectionReset),
            Ok(((), peer())),
        ]);
        assert_eq!(elapsed_until_connection(script).await, ACCEPT_BACKOFF);
    }

    #[test]
    fn connection_errors_have_no_backoff_and_others_have_one() {
        for kind in [
            io::ErrorKind::ConnectionAborted,
            io::ErrorKind::ConnectionReset,
            io::ErrorKind::ConnectionRefused,
            io::ErrorKind::Interrupted,
        ] {
            assert_eq!(accept_backoff(&io::Error::from(kind)), None);
        }
        for error in [
            io::Error::from_raw_os_error(24),
            io::Error::from_raw_os_error(23),
            io::Error::from(io::ErrorKind::Other),
        ] {
            assert_eq!(accept_backoff(&error), Some(ACCEPT_BACKOFF));
        }
    }
}
