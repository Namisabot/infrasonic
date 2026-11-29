// SPDX-License-Identifier: GPL-3.0-only
//! What the page and the workers share for talking to JavaScript.

use js_sys::{Reflect, Uint8Array};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{ReadableStreamDefaultReader, Response};

/// The text of a JavaScript error: its message, or what it says of itself.
pub fn err(e: JsValue) -> String {
    e.as_string()
        .or_else(|| {
            Reflect::get(&e, &"message".into())
                .ok()
                .and_then(|m| m.as_string())
        })
        .unwrap_or_else(|| format!("{e:?}"))
}

/// Hand the body of `resp` to `take` piece by piece as it arrives, so that nothing more than a
/// piece is held unless `take` keeps it. Stops at the first error: one of reading (made by
/// `failed`) or one `take` returns, which also cancels the download.
pub async fn read_body<E>(
    resp: &Response,
    failed: impl Fn(String) -> E,
    mut take: impl FnMut(Uint8Array) -> Result<(), E>,
) -> Result<(), E> {
    let reader: ReadableStreamDefaultReader = resp
        .body()
        .ok_or_else(|| failed("no response body".into()))?
        .get_reader()
        .unchecked_into();
    loop {
        let chunk = JsFuture::from(reader.read())
            .await
            .map_err(|e| failed(err(e)))?;
        if Reflect::get(&chunk, &"done".into()).is_ok_and(|d| d.is_truthy()) {
            return Ok(());
        }
        let part = Reflect::get(&chunk, &"value".into())
            .ok()
            .and_then(|v| v.dyn_into::<Uint8Array>().ok())
            .ok_or_else(|| failed("no bytes in the response".into()))?;
        if let Err(e) = take(part) {
            let _ = reader.cancel();
            return Err(e);
        }
    }
}
