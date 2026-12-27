use jni::{
    JNIEnv,
    objects::{JObject, JString},
    sys::jstring,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use tuldmi_phone_link::Visit;
use zeroize::Zeroizing;

#[unsafe(no_mangle)]
pub extern "system" fn Java_us_spillerstech_tuldmi_PhoneTransfer_send(
    mut env: JNIEnv,
    _: JObject,
    code: JString,
    visit: JString,
) -> jstring {
    let result = catch_unwind(AssertUnwindSafe(|| -> Result<String, String> {
        let code = Zeroizing::new(String::from(env.get_string(&code).map_err(|_| "Invalid code.")?));
        let visit = Zeroizing::new(String::from(env.get_string(&visit).map_err(|_| "Invalid visit.")?));
        let visit = Visit::decode(visit.as_bytes())?;
        let receipt = tauri::async_runtime::block_on(tuldmi_phone_link::send(&code, &visit))?;
        serde_json::to_string(&receipt).map_err(|_| "Couldn’t read the desktop receipt.".into())
    }));
    match result {
        Ok(Ok(receipt)) => env.new_string(receipt).map(JString::into_raw).unwrap_or_default(),
        outcome => {
            let message = match outcome {
                Ok(Err(message)) => message,
                _ => "Couldn’t transfer the visit.".into(),
            };
            let _ = env.throw_new("java/lang/IllegalStateException", message);
            std::ptr::null_mut()
        }
    }
}
