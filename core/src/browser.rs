//! Browser binding to the same Secret Chat implementation used by native clients.
use super::*;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub struct BrowserSecret { device: *mut TektalkSecretDevice }
fn failure() -> JsValue { JsValue::from_str("Secret Chat Core rejected the operation") }
impl BrowserSecret {
    fn take(value: *mut std::ffi::c_char) -> Result<String, JsValue> {
        if value.is_null() { return Err(failure()); }
        let text = unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned();
        unsafe { tektalk_string_destroy(value) };
        Ok(text)
    }
}
#[wasm_bindgen]
impl BrowserSecret {
    #[wasm_bindgen(constructor)]
    pub fn new(user: &str, device: &str, snapshot: Option<String>) -> Result<BrowserSecret, JsValue> {
        let handle = if let Some(snapshot) = snapshot {
            let input = CString::new(snapshot).map_err(|_| failure())?;
            unsafe { tektalk_secret_restore_json(input.as_ptr()) }
        } else {
            let user = CString::new(user).map_err(|_| failure())?;
            let device = CString::new(device).map_err(|_| failure())?;
            unsafe { tektalk_secret_device_create(user.as_ptr(), device.as_ptr()) }
        };
        if handle.is_null() { return Err(failure()); }
        Ok(Self { device: handle })
    }
    pub fn bundle(&self) -> Result<String, JsValue> { Self::take(unsafe { tektalk_secret_public_bundle_json(self.device) }) }
    pub fn snapshot(&self) -> Result<String, JsValue> { Self::take(unsafe { tektalk_secret_snapshot_json(self.device) }) }
    pub fn begin(&mut self, conversation: &str, kind: &str, epoch: u64, bundles: &str) -> Result<String, JsValue> {
        let c = CString::new(conversation).map_err(|_| failure())?;
        let k = CString::new(kind).map_err(|_| failure())?;
        let b = CString::new(bundles).map_err(|_| failure())?;
        Self::take(unsafe { tektalk_secret_begin_epoch_json(self.device, c.as_ptr(), k.as_ptr(), epoch, b.as_ptr()) })
    }
    pub fn accept(&mut self, conversation: &str, sender: &str, kind: &str, epoch: u64, packet: &str) -> Result<(), JsValue> {
        let c = CString::new(conversation).map_err(|_| failure())?;
        let s = CString::new(sender).map_err(|_| failure())?;
        let k = CString::new(kind).map_err(|_| failure())?;
        let p = CString::new(packet).map_err(|_| failure())?;
        if unsafe { tektalk_secret_accept_key_json(self.device, c.as_ptr(), s.as_ptr(), k.as_ptr(), epoch, p.as_ptr()) } == 1 { Ok(()) } else { Err(failure()) }
    }
    pub fn encrypt(&mut self, conversation: &str, epoch: u64, text: &str) -> Result<String, JsValue> {
        let c = CString::new(conversation).map_err(|_| failure())?;
        let p = CString::new(text).map_err(|_| failure())?;
        Self::take(unsafe { tektalk_secret_encrypt_json(self.device, c.as_ptr(), epoch, p.as_ptr()) })
    }
    pub fn decrypt(&mut self, message: &str) -> Result<String, JsValue> {
        let m = CString::new(message).map_err(|_| failure())?;
        Self::take(unsafe { tektalk_secret_decrypt_json(self.device, m.as_ptr()) })
    }
}
impl Drop for BrowserSecret { fn drop(&mut self) { unsafe { tektalk_secret_device_destroy(self.device) } } }
