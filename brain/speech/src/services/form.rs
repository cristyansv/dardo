//! A recording as the file of a form, and the `{"text": "..."}` that comes back.

use freefall_http::{Http, json_body};
use freefall_kernel::SpeechError;
use serde_json::Value;

use super::{patience, wav};

/// The letters between the parts. A recording is noise, in which these do not
/// come one after the other.
pub const TYPE: &str = "multipart/form-data; boundary=freefall-7Yd0aQ4mT2sX9cVb";
const LINE: &str = "--freefall-7Yd0aQ4mT2sX9cVb";

pub fn body(fields: &[(&str, &str)], samples: &[i16], rate: u32) -> Vec<u8> {
    let mut body = vec![];
    for (name, value) in fields {
        let field = format!("{LINE}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n");
        body.extend(field.into_bytes());
    }
    let file = "Content-Disposition: form-data; name=\"file\"; filename=\"audio.wav\"\r\nContent-Type: audio/wav";
    body.extend(format!("{LINE}\r\n{file}\r\n\r\n").into_bytes());
    wav::write(&mut body, samples, rate);
    body.extend(format!("\r\n{LINE}--\r\n").into_bytes());
    body
}

/// Send it to a service and get the transcript.
pub async fn send(
    http: &Http,
    url: &str,
    key: Option<String>,
    fields: &[(&str, &str)],
    samples: &[i16],
    rate: u32,
) -> Result<String, SpeechError> {
    let mut request = http
        .post(url)
        .header("content-type", TYPE)
        .timeout(patience(samples, rate));
    if let Some(key) = key {
        request = request.bearer_auth(key);
    }
    let answer = json_body(http.send(request.body(body(fields, samples, rate))).await?).await?;
    text(&answer).ok_or_else(|| SpeechError::Other("the speech service sent no transcript".into()))
}

/// `None`: the answer is something else.
pub fn text(answer: &Value) -> Option<String> {
    let text = match answer.as_object()?.get("text") {
        None | Some(Value::Null) => "",
        Some(text) => text.as_str()?,
    };
    Some(text.trim().to_owned())
}
