use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep_until};

const PACKET: usize = 1400;
const TIMER_GRAIN: Duration = Duration::from_millis(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Passage {
    Open,
    Stopped,
    Dropping,
}

#[derive(Clone, Debug)]
pub struct Link {
    pub bytes_per_second: u64,
    pub delay: Duration,
    pub passage: watch::Receiver<Passage>,
}

impl Link {
    pub fn open(bytes_per_second: u64, delay: Duration) -> Self {
        Self {
            bytes_per_second,
            delay,
            passage: watch::channel(Passage::Open).1,
        }
    }

    fn airtime(&self, bytes: usize) -> Duration {
        Duration::from_secs_f64(bytes as f64 / self.bytes_per_second as f64)
    }

    pub async fn carry(
        mut self,
        mut from: impl AsyncRead + Unpin,
        mut to: impl AsyncWrite + Unpin,
    ) {
        let (sent, mut travelling) = mpsc::unbounded_channel::<(Instant, Vec<u8>)>();
        let leaving = async move {
            let mut free = Instant::now();
            let mut packet = vec![0; PACKET];
            loop {
                let Ok(size @ 1..) = from.read(&mut packet).await else {
                    return;
                };
                drop(self.passage.wait_for(|way| *way != Passage::Stopped).await);
                if *self.passage.borrow() == Passage::Dropping {
                    continue;
                }
                let now = Instant::now();
                let start = if now > free + TIMER_GRAIN { now } else { free };
                free = start + self.airtime(size);
                sleep_until(free).await;
                if sent
                    .send((free + self.delay, packet[..size].to_vec()))
                    .is_err()
                {
                    return;
                }
            }
        };
        let arriving = async move {
            while let Some((at, packet)) = travelling.recv().await {
                sleep_until(at).await;
                if to.write_all(&packet).await.is_err() {
                    return;
                }
            }
        };
        tokio::join!(leaving, arriving);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::duplex;

    #[tokio::test(start_paused = true)]
    async fn a_link_takes_its_airtime_and_delay_and_can_be_cut() {
        let (mut near, entry) = duplex(1 << 20);
        let (exit, mut far) = duplex(1 << 20);
        let (cut, passage) = watch::channel(Passage::Open);
        let delay = Duration::from_millis(150);
        let link = Link {
            passage,
            ..Link::open(125_000, delay)
        };
        let running = tokio::spawn(link.carry(entry, exit));
        let start = Instant::now();
        near.write_all(&[7; 125_000]).await.unwrap();
        let mut received = vec![0; 125_000];
        far.read_exact(&mut received).await.unwrap();
        let took = start.elapsed();
        assert!(took >= Duration::from_secs(1) + delay, "{took:?}");
        assert!(took < Duration::from_millis(1200), "{took:?}");
        cut.send_replace(Passage::Stopped);
        near.write_all(&[7; 10]).await.unwrap();
        let held = tokio::time::timeout(Duration::from_secs(60), far.read_u8()).await;
        assert!(held.is_err());
        cut.send_replace(Passage::Open);
        far.read_exact(&mut received[..10]).await.unwrap();
        cut.send_replace(Passage::Dropping);
        near.write_all(&[7; 10]).await.unwrap();
        drop(near);
        running.await.unwrap();
        assert_eq!(far.read(&mut received).await.unwrap(), 0);
    }
}
