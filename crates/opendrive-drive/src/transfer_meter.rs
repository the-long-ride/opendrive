//! Recent Google Drive file payload throughput, shared across account clients.

use crate::{DriveError, Result};
use bytes::{Bytes, BytesMut};
use std::sync::Mutex;
use std::time::Instant;

const BUCKET_MILLIS: u128 = 250;
const BUCKET_COUNT: usize = 8;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransferRates {
    pub download_bytes_per_sec: u64,
    pub upload_bytes_per_sec: u64,
}

#[derive(Clone, Copy, Default)]
struct TransferBytes {
    download: u64,
    upload: u64,
}

#[derive(Default)]
struct TransferSample {
    bucket: usize,
    totals: [TransferBytes; BUCKET_COUNT],
}

impl TransferSample {
    fn advance(&mut self, bucket: usize) {
        let first = (self.bucket + 1).max(bucket.saturating_sub(BUCKET_COUNT - 1));
        for elapsed in first..=bucket {
            self.totals[elapsed % BUCKET_COUNT] = TransferBytes::default();
        }
        self.bucket = bucket;
    }
}

pub struct TransferMeter {
    started_at: Instant,
    sample: Mutex<TransferSample>,
}

impl Default for TransferMeter {
    fn default() -> Self {
        Self {
            started_at: Instant::now(),
            sample: Mutex::default(),
        }
    }
}

impl TransferMeter {
    fn current_bucket(&self) -> usize {
        (self.started_at.elapsed().as_millis() / BUCKET_MILLIS) as usize
    }

    fn record(&self, update: impl FnOnce(&mut TransferBytes)) {
        let mut sample = self.sample.lock().expect("transfer meter lock");
        let bucket = self.current_bucket();
        sample.advance(bucket);
        update(&mut sample.totals[bucket % BUCKET_COUNT]);
    }

    pub(crate) fn record_upload(&self, bytes: u64) {
        self.record(|total| total.upload += bytes);
    }

    fn record_download(&self, bytes: u64) {
        self.record(|total| total.download += bytes);
    }

    pub(crate) async fn read_download(&self, mut response: reqwest::Response) -> Result<Bytes> {
        let mut body = BytesMut::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|e| DriveError::Http(e.to_string()))?
        {
            self.record_download(chunk.len() as u64);
            body.extend_from_slice(&chunk);
        }
        Ok(body.freeze())
    }

    pub fn rates(&self) -> TransferRates {
        let mut sample = self.sample.lock().expect("transfer meter lock");
        sample.advance(self.current_bucket());
        let download: u64 = sample.totals.iter().map(|total| total.download).sum();
        let upload: u64 = sample.totals.iter().map(|total| total.upload).sum();
        TransferRates {
            download_bytes_per_sec: download / 2,
            upload_bytes_per_sec: upload / 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn directional_rates_drop_to_zero_after_activity_expires() {
        let mut meter = TransferMeter::default();
        meter.record_download(1024);
        meter.record_upload(2048);
        let expected = TransferRates {
            download_bytes_per_sec: 512,
            upload_bytes_per_sec: 1024,
        };
        assert_eq!(meter.rates(), expected);
        meter.started_at -= Duration::from_secs(1);
        assert_eq!(meter.rates(), expected);
        meter.started_at -= Duration::from_secs(1);
        assert_eq!(meter.rates(), TransferRates::default());
        meter.started_at -= Duration::from_secs(10);
        assert_eq!(meter.rates(), TransferRates::default());
    }

    #[tokio::test]
    async fn download_rate_updates_before_the_response_finishes() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (finish, wait_for_finish) = tokio::sync::oneshot::channel();
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            assert!(stream.read(&mut [0; 2048]).await.unwrap() > 0);
            stream
                .write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Length: 8\r\n\r\npart")
                .await
                .unwrap();
            wait_for_finish.await.unwrap();
            stream.write_all(b"done").await.unwrap();
        });
        let response = reqwest::get(format!("http://{address}/range"))
            .await
            .unwrap();
        let meter = std::sync::Arc::new(TransferMeter::default());
        let meter_for_body = meter.clone();
        let body =
            tokio::spawn(async move { meter_for_body.read_download(response).await.unwrap() });
        tokio::time::timeout(Duration::from_secs(2), async {
            while meter.rates().download_bytes_per_sec == 0 {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(meter.rates().download_bytes_per_sec, 2);
        assert!(!body.is_finished());
        finish.send(()).unwrap();
        assert_eq!(body.await.unwrap().as_ref(), b"partdone");
        server.await.unwrap();
    }
}
