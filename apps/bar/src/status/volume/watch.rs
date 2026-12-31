//! Background Core Audio watcher: registers `IAudioEndpointVolumeCallback` on the default render endpoint and
//! `IMMNotificationClient` on `MMDeviceEnumerator` so volume, mute, and default-device changes push immediately.

use super::*;
use super::state::{VolumeSnapshot, scalar_to_percent, should_drop_enumerator_hresult, should_rebind_on_default};
use std::sync::mpsc::{SyncSender, sync_channel};
use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::PROPERTYKEY,
        Media::Audio::{
            AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, EDataFlow, ERole,
            Endpoints::{IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl},
            IMMNotificationClient, IMMNotificationClient_Impl,
        },
        System::Com::{COINIT_MULTITHREADED, CoUninitialize},
    },
    core::{PCWSTR, implement},
};

// Only the periodic safety check uses this hint. User actions, default device
// changes and endpoint callbacks always wake the worker immediately.
static PUSH_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn volume_push_ready() -> bool { PUSH_READY.load(Relaxed) }

#[implement(IAudioEndpointVolumeCallback)]
struct EndpointCallback {
    generation: u64,
}

impl IAudioEndpointVolumeCallback_Impl for EndpointCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if pnotify.is_null() {
            return Ok(());
        }
        let data = unsafe { &*pnotify };
        let is_self = data.guidEventContext == TOPBAR_EVENT_CTX;
        let mut sync = hub();
        let turn = sync.turn();
        let should_post = sync.on_notify(
            self.generation,
            data.fMasterVolume,
            data.bMuted.as_bool(),
            is_self,
            turn,
        );
        drop(sync);
        if should_post {
            post_volume_read();
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceClient {
    tx: SyncSender<()>,
}

impl DeviceClient {
    fn signal_rebind(&self) {
        let _ = self.tx.try_send(());
    }
}

impl IMMNotificationClient_Impl for DeviceClient_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        self.signal_rebind();
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.signal_rebind();
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        self.signal_rebind();
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> windows::core::Result<()> {
        if should_rebind_on_default(flow.0, role.0) {
            self.signal_rebind();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> windows::core::Result<()> {
        if *key == PKEY_Device_FriendlyName {
            self.signal_rebind();
        }
        Ok(())
    }
}

/// Active `IAudioEndpointVolume` binding with RAII callback unregistration so switching devices or exiting never leaks.
struct BoundEndpoint {
    ep: IAudioEndpointVolume,
    cb: Option<IAudioEndpointVolumeCallback>,
    generation: u64,
    id: String,
    name: String,
}

impl Drop for BoundEndpoint {
    fn drop(&mut self) {
        hub().clear_generation();
        unsafe {
            if let Some(cb) = &self.cb { let _ = self.ep.UnregisterControlChangeNotify(cb); }
        }
    }
}

/// Owns the worker thread's `IMMDeviceEnumerator`, `IMMNotificationClient`, and bound default endpoint.
struct AudioWatcher {
    en: Option<(IMMDeviceEnumerator, IMMNotificationClient)>,
    bound: Option<BoundEndpoint>,
    tx: SyncSender<()>,
}

impl Drop for AudioWatcher {
    fn drop(&mut self) {
        PUSH_READY.store(false, Relaxed);
        self.bound = None;
        self.drop_enumerator();
    }
}

impl AudioWatcher {
    fn new(tx: SyncSender<()>) -> Self {
        Self { en: None, bound: None, tx }
    }

    fn drop_enumerator(&mut self) {
        if let Some((en, client)) = self.en.take() {
            unsafe {
                let _ = en.UnregisterEndpointNotificationCallback(&client);
            }
        }
    }

    unsafe fn ensure_enumerator(&mut self) -> Option<IMMDeviceEnumerator> {
        if let Some((en, _)) = &self.en {
            return Some(en.clone());
        }
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let client: IMMNotificationClient = DeviceClient {
            tx: self.tx.clone(),
        }.into();
        if en.RegisterEndpointNotificationCallback(&client).is_ok() {
            self.en = Some((en.clone(), client));
            Some(en)
        } else {
            None
        }
    }

    unsafe fn read_endpoint(ep: &IAudioEndpointVolume) -> Option<(i32, bool)> {
        let vol = scalar_to_percent(ep.GetMasterVolumeLevelScalar().ok()?)?;
        let muted = ep.GetMute().ok()?.as_bool();
        Some((vol, muted))
    }

    /// Ensures we are bound to the current default render/console endpoint and returns its latest snapshot.
    unsafe fn sync_binding(&mut self) -> VolumeSnapshot {
        let Some(en) = self.ensure_enumerator() else {
            self.bound = None;
            return VolumeSnapshot::unavailable();
        };
        let dev = match en.GetDefaultAudioEndpoint(eRender, eConsole) {
            Ok(dev) => dev,
            Err(err) => {
                self.bound = None;
                if should_drop_enumerator_hresult(err.code().0) {
                    self.drop_enumerator(); // audio service may have restarted: recreate enumerator on next poll
                }
                return VolumeSnapshot::unavailable();
            }
        };
        let Some(id) = nativebar_common::audio::dev_id(&dev) else {
            self.bound = None;
            return VolumeSnapshot::unavailable();
        };
        let name = nativebar_common::audio::dev_name(&dev);

        if let Some(bound) = &mut self.bound {
            if bound.id == id {
                if bound.name != name {
                    bound.name = name.clone();
                    hub().set_device_name(name.clone());
                }
                if let Some(vol) = Self::read_endpoint(&bound.ep) {
                    return VolumeSnapshot { vol, name };
                }
                // Existing proxy failed (e.g. endpoint invalidated): drop and re-activate below.
            }
        }

        // Unregister old callback before binding the new endpoint.
        self.bound = None;
        let Ok(ep) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else {
            return VolumeSnapshot::unavailable();
        };
        let generation = hub().begin_generation(name.clone());
        let cb: IAudioEndpointVolumeCallback = EndpointCallback { generation }.into();
        // A driver without callbacks can still be controlled and polled.
        let cb = ep.RegisterControlChangeNotify(&cb).is_ok().then_some(cb);
        let vol = Self::read_endpoint(&ep).unwrap_or((-1, false));
        self.bound = Some(BoundEndpoint { ep, cb, generation, id, name: name.clone() });
        VolumeSnapshot { vol, name }
    }

    unsafe fn refresh(&mut self) {
        let (turn, write) = hub().begin_read();
        let mut snap = self.sync_binding();
        // sync_binding checked the current default device ID. Writes use that
        // exact bound interface and cannot follow a switch to a new endpoint.
        if let (Some(write), Some(bound)) = (write, &self.bound)
            && write.targets(bound.generation) && snap.vol.0 >= 0 {
            let level_ok = write.level.is_none_or(|v| {
                bound.ep.SetMasterVolumeLevelScalar(v as f32 / 100.0, &TOPBAR_EVENT_CTX).is_ok()
            });
            if level_ok && snap.vol.1 != write.mute {
                let _ = bound.ep.SetMute(write.mute, &TOPBAR_EVENT_CTX);
            }
            snap.vol = Self::read_endpoint(&bound.ep).unwrap_or((-1, false));
        }
        PUSH_READY.store(snap.vol.0 >= 0 && self.en.is_some()
            && self.bound.as_ref().is_some_and(|bound| bound.cb.is_some()), Relaxed);
        if hub().finish_read(turn, snap) { post_volume_read(); }
    }
}

pub(super) fn spawn_watcher(initial_vol: (i32, bool), initial_name: String) -> Option<SyncSender<()>> {
    hub().seed(initial_vol, initial_name);
    let (tx, rx) = sync_channel(1);
    let tx_worker = tx.clone();
    let started = crate::shared::spawn(move || unsafe {
        let com_ok = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
        {
            let mut watcher = AudioWatcher::new(tx_worker);
            watcher.refresh();
            while rx.recv().is_ok() { watcher.refresh(); }
        }
        if com_ok { CoUninitialize(); }
    });
    started.then_some(tx)
}
