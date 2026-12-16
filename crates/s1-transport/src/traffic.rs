use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::task::{Context, Poll, ready};

use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::watch;

#[derive(Clone, Debug, Default)]
pub struct Traffic {
    framed: Arc<AtomicU64>,
    sent: Arc<watch::Sender<u64>>,
}

impl Traffic {
    pub fn framed(&self) -> u64 {
        self.framed.load(Ordering::Acquire)
    }

    pub fn sent(&self) -> u64 {
        *self.sent.borrow()
    }

    pub fn record_sent(&self, bytes: usize) {
        self.sent.send_modify(|total| *total += bytes as u64);
    }

    pub async fn sent_up_to(&self, end: u64) {
        let mut sent = self.sent.subscribe();
        let _reached = sent.wait_for(|total| *total >= end).await;
    }

    pub(crate) fn record_framed(&self, bytes: usize) {
        self.framed.fetch_add(bytes as u64, Ordering::AcqRel);
    }
}

pub(crate) struct Metered<I> {
    io: I,
    traffic: Traffic,
}

impl<I> Metered<I> {
    pub(crate) fn new(io: I, traffic: Traffic) -> Self {
        Self { io, traffic }
    }
}

impl<I: AsyncRead + Unpin> AsyncRead for Metered<I> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_read(cx, buf)
    }
}

impl<I: AsyncWrite + Unpin> AsyncWrite for Metered<I> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let written = ready!(Pin::new(&mut self.io).poll_write(cx, buf))?;
        self.traffic.record_sent(written);
        Poll::Ready(Ok(written))
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.io).poll_shutdown(cx)
    }
}
