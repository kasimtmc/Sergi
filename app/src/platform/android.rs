//! Android's side: SergiBridge (android/…/SergiBridge.kt) called through KompozR's JNI binding. The bridge
//! object is kept as a global reference from `nativeInit`; calls come from the UI thread or the workers (attached).

#![allow(unsafe_code)]

use super::{Bridge, Permission};
use sergi_index::{MediaItem, MediaKind, media_from_rows};
use kompoz::platform::android::jni::{Env, Global, JNIEnv, JObject, MethodId, Vm, jclass, jvalue};
use std::ffi::CStr;
use std::fs::File;
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

struct Android {
    vm: Vm,
    object: Global,
}

// SAFETY: a global reference is valid on any thread; every call attaches the calling thread first.
unsafe impl Send for Android {}
// SAFETY: as above.
unsafe impl Sync for Android {}

static ANDROID: OnceLock<Android> = OnceLock::new();

/// Before `nativeInit` (the activity's onCreate, just after the library loads): no items, no permission.
struct NotReady;

impl Bridge for NotReady {
    fn has(&self, _f: super::Feature) -> bool {
        true
    }
    fn query_media(&self, _: bool) -> Vec<MediaItem> {
        Vec::new()
    }
    fn permission(&self) -> Permission {
        Permission::None
    }
    fn request_permission(&self) {}
    fn thumbnail(&self, _: &MediaItem, _: u32, _: &Path) -> bool {
        false
    }
    fn cache_dir(&self) -> PathBuf {
        std::env::temp_dir()
    }
    fn models_dir(&self) -> PathBuf {
        std::env::temp_dir()
    }
    fn open_external(&self, _: &MediaItem) {}
    fn share_opened(&self) {}
    fn konrul_status(&self) -> Option<sergi_index::konrul::KonrulStatus> {
        None
    }
    fn send_to_device(&self, _: &[MediaItem], _: Option<&str>) {}
    fn set_shown(&self, _: &[super::Shown]) {}
    fn konrul_transfer(&self, _: &str) -> Option<sergi_index::konrul::Transfer> {
        None
    }
    fn cancel_transfer(&self, _: &str) {}
    fn save_copy(&self, _: &MediaItem, _: &Path, _: &str) -> Option<i64> {
        None
    }
    fn overwrite(&self, _: &MediaItem, _: &Path) {}
    fn share(&self, _: &[MediaItem]) {}
    fn set_favorite(&self, _: &[MediaItem], _: bool) {}
    fn trash(&self, _: &[MediaItem], _: bool) {}
    fn delete_forever(&self, _: &[MediaItem]) {}
}

pub fn bridge() -> &'static dyn Bridge {
    match ANDROID.get() {
        Some(a) => a,
        None => &NotReady,
    }
}

impl Android {
    fn call<T>(&self, name: &CStr, signature: &CStr, f: impl FnOnce(&Env<'static>, JObject, MethodId) -> Option<T>) -> Option<T> {
        let env = self.vm.attach()?;
        let class = env.class_of(self.object.object())?;
        let method = env.method(&class, name, signature)?;
        f(&env, self.object.object(), method)
    }
}

impl Android {
    /// A bridge method from bytes to bytes (none: an empty answer).
    fn bytes_call(&self, name: &CStr, bytes: &[u8]) -> Option<Vec<u8>> {
        self.call(name, c"([B)[B", |env, obj, m| {
            let b = env.new_bytes(bytes)?;
            env.bytes(env.call_object(obj, m, &[jvalue::from(b.object())])?.object())
        })
        .filter(|b| !b.is_empty())
    }

    /// A bridge method taking the items' rows (and a flag, if `flag`).
    /// A path the bridge's `name` (no arguments) gives.
    fn path_call(&self, name: &CStr) -> Option<PathBuf> {
        let text = self.call(name, c"()[B", |env, obj, m| env.utf8(env.call_object(obj, m, &[])?.object()))?;
        (!text.is_empty()).then(|| PathBuf::from(text))
    }

    fn rows_call(&self, name: &CStr, signature: &CStr, items: &[MediaItem], flag: Option<bool>) {
        let rows = super::action_rows(items);
        self.call(name, signature, |env, obj, m| {
            let bytes = env.new_bytes(rows.as_bytes())?;
            let mut args = vec![jvalue::from(bytes.object())];
            args.extend(flag.map(jvalue::from));
            env.call_void(obj, m, &args).then_some(())
        });
    }
}

impl Bridge for Android {
    fn has(&self, _f: super::Feature) -> bool {
        true
    }
    fn query_media(&self, include_trashed: bool) -> Vec<MediaItem> {
        self.call(c"queryMedia", c"(Z)[B", |env, obj, m| {
            let rows = env.call_object(obj, m, &[jvalue::from(include_trashed)])?;
            env.utf8(rows.object())
        })
        .map(|text| media_from_rows(&text))
        .unwrap_or_default()
    }

    fn permission(&self) -> Permission {
        match self.call(c"permissionState", c"()I", |env, obj, m| env.call_int(obj, m, &[])) {
            Some(2) => Permission::Full,
            Some(1) => Permission::Partial,
            _ => Permission::None,
        }
    }

    fn request_permission(&self) {
        self.call(c"requestPermission", c"()V", |env, obj, m| env.call_void(obj, m, &[]).then_some(()));
    }

    fn thumbnail(&self, item: &MediaItem, size: u32, out: &Path) -> bool {
        self.call(c"thumbnail", c"(JZI[B)Z", |env, obj, m| {
            let path = env.new_bytes(out.to_string_lossy().as_bytes())?;
            Some(env.call_boolean(
                obj,
                m,
                &[
                    jvalue::from(item.id),
                    jvalue::from(item.kind == MediaKind::Video),
                    jvalue::from(size as i32),
                    jvalue::from(path.object()),
                ],
            ))
        })
        .unwrap_or(false)
    }

    fn share(&self, items: &[MediaItem]) {
        self.rows_call(c"share", c"([B)V", items, None);
    }

    fn set_favorite(&self, items: &[MediaItem], favorite: bool) {
        self.rows_call(c"setFavorite", c"([BZ)V", items, Some(favorite));
    }

    fn trash(&self, items: &[MediaItem], to_trash: bool) {
        self.rows_call(c"trash", c"([BZ)V", items, Some(to_trash));
    }

    fn delete_forever(&self, items: &[MediaItem]) {
        self.rows_call(c"deleteForever", c"([B)V", items, None);
    }

    fn albums_root(&self) -> Option<PathBuf> {
        self.path_call(c"picturesDir")
    }

    fn put_in_album(&self, items: &[MediaItem], dir: &Path, keep: bool) {
        let code = if keep { super::REQUEST_COPY } else { super::REQUEST_MOVE };
        let items = sergi_index::filing::to_file(items, dir);
        let place = self.path_call(c"storageRoot").and_then(|root| sergi_index::filing::relative_to(dir, &root));
        let (Some(place), false) = (place, items.is_empty()) else {
            super::log(&format!("into an album: nothing to put in {}", dir.display()));
            return super::request_result(code, false);
        };
        let rows = super::action_rows(&items);
        self.call(c"putInAlbum", c"([B[BZ)V", |env, obj, m| {
            let (r, p) = (env.new_bytes(rows.as_bytes())?, env.new_bytes(place.as_bytes())?);
            env.call_void(obj, m, &[jvalue::from(r.object()), jvalue::from(p.object()), jvalue::from(keep)]).then_some(())
        });
    }

    fn import_dropped(&self, uris: &[String], dir: &Path) {
        let place = self.path_call(c"storageRoot").and_then(|root| sergi_index::filing::relative_to(dir, &root));
        let Some(place) = place.filter(|_| !uris.is_empty()) else {
            super::log(&format!("dropped: nothing to put in {}", dir.display()));
            return;
        };
        let list = uris.join("\n");
        self.call(c"importDropped", c"([B[B)V", |env, obj, m| {
            let (u, p) = (env.new_bytes(list.as_bytes())?, env.new_bytes(place.as_bytes())?);
            env.call_void(obj, m, &[jvalue::from(u.object()), jvalue::from(p.object())]).then_some(())
        });
    }

    fn konrul_status(&self) -> Option<sergi_index::konrul::KonrulStatus> {
        crate::konrul::read_status()
    }

    fn leave(&self) {
        self.call(c"leave", c"()V", |env, obj, m| env.call_void(obj, m, &[]).then_some(()));
    }

    fn send_to_device(&self, items: &[MediaItem], device: Option<&str>) {
        let rows = super::action_rows(items);
        let device = device.unwrap_or("").to_string();
        self.call(c"sendToComputer", c"([B[B)V", |env, obj, m| {
            let (r, d) = (env.new_bytes(rows.as_bytes())?, env.new_bytes(device.as_bytes())?);
            env.call_void(obj, m, &[jvalue::from(r.object()), jvalue::from(d.object())]).then_some(())
        });
    }

    fn konrul_transfer(&self, id: &str) -> Option<sergi_index::konrul::Transfer> {
        crate::konrul::read_transfer(id)
    }

    /// Konrul's provider's `request` method (none when Konrul isn't installed or doesn't let Sergi call).
    fn konrul_call(&self, line: &str) -> Option<String> {
        use kompoz::lifecycle::BundleGetters as _;
        use kompoz::prelude::ContentResolver;
        let t = std::time::Instant::now();
        let answer = ContentResolver::default().try_call_authority("com.plyg.airlink.api", "request", Some(line), None);
        let method = line.split("\"method\":\"").nth(1).and_then(|m| m.split('"').next()).unwrap_or("?");
        crate::perf::took(&format!("Konrul's {method}"), t);
        answer.ok().flatten()?.get_string("response").filter(|r| !r.is_empty())
    }

    fn cancel_transfer(&self, id: &str) {
        self.call(c"cancelTransfer", c"([B)V", |env, obj, m| {
            let i = env.new_bytes(id.as_bytes())?;
            env.call_void(obj, m, &[jvalue::from(i.object())]).then_some(())
        });
    }

    fn set_shown(&self, shown: &[super::Shown]) {
        let rows = super::shown_rows(shown);
        self.call(c"setShown", c"([B)V", |env, obj, m| {
            let r = env.new_bytes(rows.as_bytes())?;
            env.call_void(obj, m, &[jvalue::from(r.object())]).then_some(())
        });
    }

    fn save_copy(&self, src: &MediaItem, temp: &Path, name: &str) -> Option<i64> {
        self.call(c"saveCopy", c"(J[B[B)J", |env, obj, m| {
            let (t, n) = (env.new_bytes(temp.to_string_lossy().as_bytes())?, env.new_bytes(name.as_bytes())?);
            env.call_long(obj, m, &[jvalue::from(src.id), jvalue::from(t.object()), jvalue::from(n.object())])
        })
        .filter(|&id| id >= 0)
    }

    fn overwrite(&self, src: &MediaItem, temp: &Path) {
        self.call(c"overwrite", c"(J[B)V", |env, obj, m| {
            let t = env.new_bytes(temp.to_string_lossy().as_bytes())?;
            env.call_void(obj, m, &[jvalue::from(src.id), jvalue::from(t.object())]).then_some(())
        });
    }

    fn share_opened(&self) {
        self.call(c"shareOpened", c"()V", |env, obj, m| env.call_void(obj, m, &[]).then_some(()));
    }

    fn open_external(&self, item: &MediaItem) {
        self.call(c"viewExternal", c"(JZ)V", |env, obj, m| {
            env.call_void(obj, m, &[jvalue::from(item.id), jvalue::from(item.kind == MediaKind::Video)]).then_some(())
        });
    }

    fn edit_video(&self, item: &MediaItem, start_ms: i64, end_ms: i64, rotation: i32, mute: bool, name: &str) -> Option<i64> {
        self.call(c"editVideo", c"(JJJIZ[B)J", |env, obj, m| {
            let n = env.new_bytes(name.as_bytes())?;
            env.call_long(
                obj,
                m,
                &[
                    jvalue::from(item.id),
                    jvalue::from(start_ms * 1000),
                    jvalue::from(end_ms * 1000),
                    jvalue::from(rotation),
                    jvalue::from(mute),
                    jvalue::from(n.object()),
                ],
            )
        })
        .filter(|&id| id >= 0)
    }

    fn insert_video(&self, file: &Path, source: &MediaItem, name: &str) -> Option<i64> {
        self.call(c"insertVideoFile", c"([BJ[B)J", |env, obj, m| {
            let f = env.new_bytes(file.to_string_lossy().as_bytes())?;
            let n = env.new_bytes(name.as_bytes())?;
            env.call_long(obj, m, &[jvalue::from(f.object()), jvalue::from(source.id), jvalue::from(n.object())])
        })
        .filter(|&id| id >= 0)
    }

    fn video_location(&self, path: &str) -> Option<(f64, f64)> {
        let text = self.call(c"videoLocation", c"([B)[B", |env, obj, m| {
            let p = env.new_bytes(path.as_bytes())?;
            env.utf8(env.call_object(obj, m, &[jvalue::from(p.object())])?.object())
        })?;
        let (a, b) = text.split_once(',')?;
        Some((a.parse().ok()?, b.parse().ok()?))
    }

    fn has_location(&self) -> bool {
        self.call(c"hasLocation", c"()Z", |env, obj, m| Some(env.call_boolean(obj, m, &[]))).unwrap_or(false)
    }

    fn country_name(&self, code: &str) -> String {
        self.call(c"countryName", c"([B)[B", |env, obj, m| {
            let c = env.new_bytes(code.as_bytes())?;
            env.utf8(env.call_object(obj, m, &[jvalue::from(c.object())])?.object())
        })
        .unwrap_or_else(|| code.to_string())
    }

    fn system_screen_open(&self) -> bool {
        self.call(c"isSystemScreenOpen", c"()Z", |env, obj, m| Some(env.call_boolean(obj, m, &[]))).unwrap_or(false)
    }

    fn vault_dir(&self) -> Option<PathBuf> {
        self.call(c"vaultDir", c"()[B", |env, obj, m| env.utf8(env.call_object(obj, m, &[])?.object())).map(PathBuf::from)
    }

    fn wrap_key(&self, key: &[u8]) -> Option<Vec<u8>> {
        self.bytes_call(c"wrapKey", key)
    }

    fn unwrap_key(&self, sealed: &[u8]) -> Option<Vec<u8>> {
        self.bytes_call(c"unwrapKey", sealed)
    }

    fn free_space(&self) -> u64 {
        self.call(c"freeSpace", c"()J", |env, obj, m| env.call_long(obj, m, &[])).map_or(0, |n| n.max(0) as u64)
    }

    fn original(&self, item: &MediaItem) -> super::Original {
        let fd = self.call(c"openOriginal", c"(JZ[B)I", |env, obj, m| {
            let p = env.new_bytes(item.path.as_bytes())?;
            env.call_int(obj, m, &[jvalue::from(item.id), jvalue::from(item.kind == MediaKind::Video), jvalue::from(p.object())])
        });
        match fd {
            // SAFETY: a descriptor the Kotlin side detached for this call: ours alone.
            Some(fd) if fd >= 0 => super::Original::There(unsafe { File::from_raw_fd(fd) }),
            Some(-1) => super::Original::Gone,
            _ => super::Original::Unknown,
        }
    }

    fn ask_delete(&self, items: &[MediaItem]) {
        let rows = super::action_rows(items);
        let asked = self.call(c"askVaultDelete", c"([B)V", |env, obj, m| {
            let bytes = env.new_bytes(rows.as_bytes())?;
            env.call_void(obj, m, &[jvalue::from(bytes.object())]).then_some(())
        });
        if asked.is_none() {
            super::request_result(super::REQUEST_VAULT_DELETE, false);
        }
    }

    fn put_back(&self, item: &MediaItem, to_pictures: bool) -> Option<(File, String)> {
        let text = self.call(c"putBack", c"([B[BZZJ)[B", |env, obj, m| {
            let (p, t) = (env.new_bytes(item.path.as_bytes())?, env.new_bytes(item.mime.as_bytes())?);
            let args = [
                jvalue::from(p.object()),
                jvalue::from(t.object()),
                jvalue::from(item.kind == MediaKind::Video),
                jvalue::from(to_pictures),
                jvalue::from(item.taken_ms),
            ];
            env.utf8(env.call_object(obj, m, &args)?.object())
        })?;
        let (fd, place) = text.split_once('\t')?;
        let fd: i32 = fd.parse().ok().filter(|fd| *fd >= 0)?;
        // SAFETY: a descriptor the Kotlin side detached for this call: ours alone.
        Some((unsafe { File::from_raw_fd(fd) }, place.to_string()))
    }

    fn put_back_done(&self, place: &str, keep: bool) -> bool {
        self.call(c"putBackDone", c"([BZ)Z", |env, obj, m| {
            let p = env.new_bytes(place.as_bytes())?;
            Some(env.call_boolean(obj, m, &[jvalue::from(p.object()), jvalue::from(keep)]))
        })
        .unwrap_or(false)
    }

    fn stream(&self, reader: sergi_vault::Reader) -> Option<OwnedFd> {
        let size = reader.size as i64;
        // (the Kotlin side gives it back through nativeVaultClose as the last reader closes)
        let handle = Box::into_raw(Box::new(reader)) as i64;
        let fd = self.call(c"openStream", c"(JJ)I", |env, obj, m| env.call_int(obj, m, &[jvalue::from(handle), jvalue::from(size)]))?;
        // SAFETY: a descriptor the Kotlin side detached for this call: ours alone.
        (fd >= 0).then(|| unsafe { OwnedFd::from_raw_fd(fd) })
    }

    fn set_as(&self, item: &MediaItem) {
        self.call(c"setAs", c"(J)V", |env, obj, m| env.call_void(obj, m, &[jvalue::from(item.id)]).then_some(()));
    }

    fn install_update(&self, apk: &Path) -> Result<(), crate::updates::Failure> {
        // ("": the installer took it; "permission": its settings page was opened; else what went wrong)
        let answer = self
            .call(c"installUpdate", c"([B)[B", |env, obj, m| {
                let b = env.new_bytes(apk.to_string_lossy().as_bytes())?;
                env.bytes(env.call_object(obj, m, &[jvalue::from(b.object())])?.object())
            })
            .ok_or_else(|| crate::updates::Failure::Other("the installer couldn't be reached".into()))?;
        match String::from_utf8_lossy(&answer).as_ref() {
            "" => Ok(()),
            "permission" => Err(crate::updates::Failure::Permission),
            other => Err(crate::updates::Failure::Other(other.to_string())),
        }
    }
    fn open_link(&self, target: &str) {
        let _ = self.bytes_call(c"openLink", target.as_bytes());
    }
    fn download(&self, url: &str, to: &Path) -> bool {
        self.call(c"download", c"([B[B)Z", |env, obj, m| {
            let (u, p) = (env.new_bytes(url.as_bytes())?, env.new_bytes(to.to_string_lossy().as_bytes())?);
            Some(env.call_boolean(obj, m, &[jvalue::from(u.object()), jvalue::from(p.object())]))
        })
        .unwrap_or(false)
    }
    fn models_dir(&self) -> PathBuf {
        self.call(c"modelsDir", c"()[B", |env, obj, m| env.utf8(env.call_object(obj, m, &[])?.object()))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
    }

    fn device_name(&self) -> Option<(String, String)> {
        let s = self.call(c"deviceName", c"()[B", |env, obj, m| env.utf8(env.call_object(obj, m, &[])?.object()))?;
        let (code, sold) = s.split_once('\t')?;
        Some((code.to_string(), sold.to_string()))
    }
    fn data_dir(&self) -> PathBuf {
        self.call(c"filesDir", c"()[B", |env, obj, m| env.utf8(env.call_object(obj, m, &[])?.object()))
            .map(PathBuf::from)
            .unwrap_or_else(|| self.cache_dir().join("data"))
    }

    fn cache_dir(&self) -> PathBuf {
        self.call(c"cacheDir", c"()[B", |env, obj, m| env.utf8(env.call_object(obj, m, &[])?.object()))
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeInit(env: *mut JNIEnv, _: jclass, bridge: JObject) {
    // SAFETY: the env of this native call.
    let env = unsafe { Env::from_raw(env) };
    let (Some(vm), Some(object)) = (env.vm(), env.new_global(bridge)) else { return };
    let _ = ANDROID.set(Android { vm, object });
    super::media_changed();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeMediaChanged(_: *mut JNIEnv, _: jclass) {
    super::media_changed();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeFrontChanged(_: *mut JNIEnv, _: jclass, front: u8) {
    crate::ui::privacy::front_changed(front != 0);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeRequestResult(
    _: *mut JNIEnv,
    _: jclass,
    request: i32,
    ok: u8,
) {
    // The system's confirmations (trash, delete, favorite, overwrite) report here.
    super::request_result(request, ok != 0);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeOpenMedia(_: *mut JNIEnv, _: jclass, id: i64) {
    super::open_from_outside(super::OpenRequest::Media(id));
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeOpenComing(_: *mut JNIEnv, _: jclass, failed: u8) {
    super::open_from_outside(if failed != 0 { super::OpenRequest::Failed } else { super::OpenRequest::Coming });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeOpenFile(
    env: *mut JNIEnv,
    _: jclass,
    path: JObject,
    mime: JObject,
) {
    // SAFETY: the env of this native call.
    let env = unsafe { Env::from_raw(env) };
    let (Some(path), Some(mime)) = (env.utf8(path), env.utf8(mime)) else { return };
    super::open_from_outside(super::OpenRequest::File { path: PathBuf::from(path), mime });
}

/// Another plyGround app's message through Konrul (`apps.send`'s body): Raf's photo or video of another device.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeAppMessage(env: *mut JNIEnv, _: jclass, body: JObject) {
    // SAFETY: the env of this native call.
    let env = unsafe { Env::from_raw(env) };
    let Some(body) = env.utf8(body) else { return };
    match crate::konrul::view_remote(&body) {
        Some((device, item)) if crate::konrul::first_ask(&device, &item) => super::open_from_outside(super::OpenRequest::Remote { device, item }),
        Some(_) => {}
        None => super::log("a message through Konrul Sergi doesn't know"),
    }
}

/// Bytes of an encrypted video at `offset`; null if they can't be read.
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeVaultRead(
    env: *mut JNIEnv,
    _: jclass,
    handle: i64,
    offset: i64,
    size: i32,
) -> JObject {
    // SAFETY: the env of this native call.
    let env = unsafe { Env::from_raw(env) };
    // SAFETY: `stream`'s reader, alive until nativeVaultClose; both come one after the other on one thread.
    let reader = unsafe { &*(handle as *const sergi_vault::Reader) };
    let read = reader.read_at(offset.max(0) as u64, size.max(0) as usize).ok();
    read.and_then(|b| env.new_bytes(&b)).map_or(JObject::null(), |b| b.into_object())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeVaultClose(_: *mut JNIEnv, _: jclass, handle: i64) {
    // SAFETY: `stream`'s reader, given back once.
    drop(unsafe { Box::from_raw(handle as *mut sergi_vault::Reader) });
}

/// FFmpeg's Java VM, once (plyg-mpv: av_jni_set_java_vm).
pub fn prepare_video() {
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        if let Some(a) = ANDROID.get() {
            // SAFETY: Vm is a transparent wrapper of JNI's `JavaVM *`.
            let raw: *mut std::ffi::c_void = unsafe { std::mem::transmute::<Vm, *mut std::ffi::c_void>(a.vm) };
            plyg_mpv::set_java_vm(raw);
        }
    });
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(priority: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
}

/// A line in logcat (tag "sergi", info).
pub fn log(text: &str) {
    let text = std::ffi::CString::new(text.replace('\0', "")).unwrap_or_default();
    // SAFETY: liblog's function with NUL-terminated strings.
    unsafe { __android_log_write(4, c"sergi".as_ptr(), text.as_ptr()) };
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeOpenVideo(env: *mut JNIEnv, _: jclass, fd: i32, name: JObject) {
    // SAFETY: the env of this native call.
    let env = unsafe { Env::from_raw(env) };
    let title = env.utf8(name).unwrap_or_default();
    super::open_from_outside(super::OpenRequest::Video { source: format!("fdclose://{fd}"), title });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_com_plyg_sergi_SergiBridge_nativeTransferChanged(env: *mut JNIEnv, _: jclass, id: JObject) {
    // SAFETY: the env of this native call.
    let env = unsafe { Env::from_raw(env) };
    if let Some(id) = env.utf8(id) {
        super::transfer_changed(id);
    }
}
