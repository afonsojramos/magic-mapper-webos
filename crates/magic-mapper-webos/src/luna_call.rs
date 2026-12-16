use crate::{Error, Result, Services, core};
use serde_json::Value;

pub(crate) fn call_luna(tv: &impl Services, inputs: &Value) -> Result<()> {
    let endpoint = core::luna_endpoint(inputs).map_err(|_| Error::Rejected)?;
    tv.luna(endpoint, inputs["payload"].clone()).map(|_| ())
}
