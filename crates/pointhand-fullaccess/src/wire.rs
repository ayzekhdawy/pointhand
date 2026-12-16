// SPDX-License-Identifier: Apache-2.0
// Copyright 2026 ayzekhdawy. PointHand.
//! Reading and writing one JSON line, with a size cap.

use crate::proto::MAX_LINE;
use serde_json::Value;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Ok(None) at the end of the stream.
pub async fn read_msg<R: AsyncBufRead + Unpin>(r: &mut R) -> Result<Option<Value>, String> {
    let mut buf = Vec::new();
    let n = (&mut *r)
        .take(MAX_LINE as u64 + 1)
        .read_until(b'\n', &mut buf)
        .await
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Ok(None);
    }
    if buf.len() > MAX_LINE {
        return Err("message too long".into());
    }
    serde_json::from_slice(buf.trim_ascii())
        .map(Some)
        .map_err(|e| format!("invalid message: {e}"))
}

pub async fn write_msg<W: AsyncWrite + Unpin>(w: &mut W, v: &Value) -> Result<(), String> {
    let mut line = v.to_string();
    line.push('\n');
    w.write_all(line.as_bytes())
        .await
        .map_err(|e| e.to_string())?;
    w.flush().await.map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::BufReader;

    #[tokio::test]
    async fn reads_lines_and_caps_size() {
        let mut out = Vec::new();
        write_msg(&mut out, &json!({"type": "a"})).await.unwrap();
        write_msg(&mut out, &json!({"type": "b"})).await.unwrap();
        let mut r = BufReader::new(&out[..]);
        assert_eq!(read_msg(&mut r).await.unwrap().unwrap()["type"], "a");
        assert_eq!(read_msg(&mut r).await.unwrap().unwrap()["type"], "b");
        assert!(read_msg(&mut r).await.unwrap().is_none());
        let big = vec![b'x'; MAX_LINE + 10];
        assert!(read_msg(&mut BufReader::new(&big[..])).await.is_err());
        assert!(read_msg(&mut BufReader::new(&b"not json\n"[..]))
            .await
            .is_err());
    }
}
