use super::scanning::ScanConfirmation;
use std::ffi::{CStr, CString, c_void};
use std::ptr;
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU32, Ordering},
    mpsc::sync_channel,
};
use std::time::{Duration, Instant};

use jni::{objects::JObject, refs::Global, vm::JavaVM};
use ndk::media::image_reader::{AcquireResult, ImageFormat, ImageReader};
use slint::{Image, Weak, android::AndroidApp};

use crate::{
    OgilenkoWindow, barcode, expiration_ocr, expiration_ocr::OcrFrame, scan_throttle::ScanThrottle,
    sound::BeepSignal, ui_logic,
};

#[link(name = "camera2ndk")]
unsafe extern "C" {}

pub fn pokreni_ndk_kameru(
    ui_weak: Weak<OgilenkoWindow>,
    zvucni_signal: Option<Arc<BeepSignal>>,
    app: &AndroidApp,
    ocr_aktivan: Arc<AtomicBool>,
    ocr_sesija: Arc<AtomicU32>,
) {
    let width: i32 = 640;
    let height: i32 = 480;

    // 1. Kreiranje ImageReader-a za primanje YUV_420_888 frejmova sa kamere
    let mut reader = match ImageReader::new(width, height, ImageFormat::YUV_420_888, 2) {
        Ok(r) => r,
        Err(e) => {
            log::error!("Greška pri kreiranju ImageReader-a: {:?}", e);
            return;
        }
    };

    let ui_za_listener = ui_weak.clone();
    let ugao_rotacije = Arc::new(AtomicU32::new(0));
    let ugao_za_listener = Arc::clone(&ugao_rotacije);
    let (ocr_sender, ocr_receiver) = sync_channel::<OcrFrame>(1);
    expiration_ocr::pokreni_ocr_radnika(
        ocr_receiver,
        ui_weak.clone(),
        Arc::clone(&ocr_aktivan),
        Arc::clone(&ocr_sesija),
    );
    let ocr_aktivan_za_listener = Arc::clone(&ocr_aktivan);
    let ocr_sesija_za_listener = Arc::clone(&ocr_sesija);
    let mut kontrola_skeniranja = ScanThrottle::default();
    let mut potvrda_skena = ScanConfirmation::default();
    let mut poslednji_preview: Option<Instant> = None;
    let mut poslednji_ocr_pokusaj: Option<Instant> = None;

    // 2. Listener koji se okida na svaki novi frejm sa kamere
    reader
        .set_image_listener(Box::new(move |reader| {
            let image = match reader.acquire_latest_image() {
                Ok(AcquireResult::Image(image)) => image,
                _ => return,
            };
            let Ok(stride) = image.plane_row_stride(0) else {
                return;
            };
            let Ok(y_bytes) = image.plane_data(0) else {
                return;
            };
            let stride = stride as usize;

            // A) Ograničavamo preview na 20 FPS da UI ne obrađuje svaki frejm kamere.
            let sada = Instant::now();
            if poslednji_preview.is_none_or(|poslednji| {
                sada.saturating_duration_since(poslednji) >= Duration::from_millis(50)
            }) {
                poslednji_preview = Some(sada);
                let ugao = ugao_za_listener.load(Ordering::Relaxed);
                let pixel_buffer =
                    barcode::y_u_slint_sliku(y_bytes, width as u32, height as u32, stride, ugao);
                let ui_za_sliku = ui_za_listener.clone();
                let _ = slint::invoke_from_event_loop(move || {
                    if let Some(ui) = ui_za_sliku.upgrade() {
                        ui.set_camera_frame(Image::from_rgb8(pixel_buffer));
                    }
                });
            }

            if ocr_aktivan_za_listener.load(Ordering::Acquire)
                && poslednji_ocr_pokusaj.is_none_or(|poslednji| {
                    sada.saturating_duration_since(poslednji) >= Duration::from_secs(1)
                })
            {
                let ugao = ugao_za_listener.load(Ordering::Relaxed);
                if let Some((luma, width, height)) =
                    barcode::rotiraj_y_kadar(y_bytes, width as u32, height as u32, stride, ugao)
                {
                    let frame_session = ocr_sesija_za_listener.load(Ordering::Relaxed);
                    if ocr_sender
                        .try_send((luma, width, height, frame_session))
                        .is_ok()
                    {
                        poslednji_ocr_pokusaj = Some(sada);
                    }
                }
            }

            // B) Dekodiranje se ograničava na 10 pokušaja u sekundi i pauzira između skenova.
            if kontrola_skeniranja.should_decode(Instant::now()) {
                let ugao = ugao_za_listener.load(Ordering::Relaxed);
                let kandidat =
                    barcode::dekodiraj_barkod(y_bytes, width as u32, height as u32, stride, ugao);
                if let Some(sken) = potvrda_skena.observe(kandidat) {
                    kontrola_skeniranja.register_scan(Instant::now());
                    if let Some(signal) = &zvucni_signal {
                        signal.beep();
                    }

                    log::info!(
                        "Skeniran barkod: format={}, vrednost={:?}",
                        barcode::naziv_formata(sken.format),
                        sken.text
                    );
                    let ui_za_log = ui_za_listener.clone();
                    let ocr_za_sken = Arc::clone(&ocr_aktivan_za_listener);
                    let sesija_za_sken = Arc::clone(&ocr_sesija_za_listener);
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = ui_za_log.upgrade() {
                            ui_logic::obradi_skenirani_barkod(
                                &ui,
                                sken,
                                &ocr_za_sken,
                                &sesija_za_sken,
                            );
                        }
                    });
                }
            }
        }))
        .unwrap_or_else(|e| log::error!("Ne mogu da postavim listener kamere: {e}"));

    let native_window = match reader.window() {
        Ok(window) => window,
        Err(e) => {
            log::error!("Ne mogu da dobijem NativeWindow iz ImageReader-a: {:?}", e);
            return;
        }
    };

    let mut resursi = CameraResources::new();
    resursi.manager = unsafe { ndk_sys::ACameraManager_create() };
    if resursi.manager.is_null() {
        log::error!("Ne mogu da kreiram Android CameraManager.");
        return;
    }

    // 3. Pronalaženje zadnje (BACK) kamere preko NDK CameraManager-a
    let (kamera_id, orijentacija_senzora) = match unsafe { pronadji_zadnju_kameru(resursi.manager) }
    {
        Some(kamera) => kamera,
        None => {
            log::error!("Nije pronađena zadnja kamera na uređaju (ili nedostaje CAMERA dozvola).");
            return;
        }
    };

    let rotacija_ekrana = match rotacija_ekrana_u_stepenima(app) {
        Ok(rotacija) => rotacija,
        Err(error) => {
            log::error!("Ne mogu da pročitam rotaciju Android ekrana: {error}");
            return;
        }
    };
    let Some(ugao_kadra) = ugao_rotacije_kadra(orijentacija_senzora, rotacija_ekrana) else {
        log::error!(
            "Nepodržana orijentacija kamere/ekrana: senzor={orijentacija_senzora}, ekran={rotacija_ekrana}"
        );
        return;
    };
    ugao_rotacije.store(ugao_kadra, Ordering::Relaxed);
    log::info!(
        "Orijentacija kadra: senzor={orijentacija_senzora}°, ekran={rotacija_ekrana}°, primenjujem={ugao_kadra}°"
    );

    log::info!("Otvaram kameru ID: {}", kamera_id.to_string_lossy());

    // 4. Otvaranje kamere i pokretanje neprekidnog snimanja (repeating capture request)
    let mut device_callbacks = ndk_sys::ACameraDevice_StateCallbacks {
        context: ptr::null_mut(),
        onDisconnected: Some(on_camera_disconnected),
        onError: Some(on_camera_error),
    };
    let mut device = ptr::null_mut();
    let status = unsafe {
        ndk_sys::ACameraManager_openCamera(
            resursi.manager,
            kamera_id.as_ptr(),
            &mut device_callbacks,
            &mut device,
        )
    };
    resursi.device = device;
    if !camera_status_uspesan(status) || device.is_null() {
        log::error!(
            "Neuspešno otvaranje kamere (proveri CAMERA dozvolu!): {:?}",
            status
        );
        return;
    }

    let mut output_container = ptr::null_mut();
    let status = unsafe { ndk_sys::ACaptureSessionOutputContainer_create(&mut output_container) };
    resursi.output_container = output_container;
    if !camera_status_uspesan(status) || output_container.is_null() {
        log::error!(
            "Greška pri kreiranju CaptureSession output container-a: {:?}",
            status
        );
        return;
    }

    let mut output = ptr::null_mut();
    let status =
        unsafe { ndk_sys::ACaptureSessionOutput_create(native_window.ptr().as_ptr(), &mut output) };
    resursi.output = output;
    if !camera_status_uspesan(status) || output.is_null() {
        log::error!("Greška pri kreiranju CaptureSession output-a: {:?}", status);
        return;
    }

    let status = unsafe { ndk_sys::ACaptureSessionOutputContainer_add(output_container, output) };
    if !camera_status_uspesan(status) {
        log::error!("Greška pri dodavanju CaptureSession output-a: {:?}", status);
        return;
    }

    let mut request = ptr::null_mut();
    let status = unsafe {
        ndk_sys::ACameraDevice_createCaptureRequest(
            device,
            ndk_sys::ACameraDevice_request_template::TEMPLATE_PREVIEW,
            &mut request,
        )
    };
    resursi.request = request;
    if !camera_status_uspesan(status) || request.is_null() {
        log::error!("Greška pri kreiranju CaptureRequest-a: {:?}", status);
        return;
    }

    let mut output_target = ptr::null_mut();
    let status = unsafe {
        ndk_sys::ACameraOutputTarget_create(native_window.ptr().as_ptr(), &mut output_target)
    };
    resursi.output_target = output_target;
    if !camera_status_uspesan(status) || output_target.is_null() {
        log::error!("Greška pri kreiranju OutputTarget-a: {:?}", status);
        return;
    }

    let status = unsafe { ndk_sys::ACaptureRequest_addTarget(request, output_target) };
    if !camera_status_uspesan(status) {
        log::error!("Greška pri dodavanju OutputTarget-a: {:?}", status);
        return;
    }

    let mut session_callbacks = ndk_sys::ACameraCaptureSession_stateCallbacks {
        context: ptr::null_mut(),
        onClosed: Some(on_session_closed),
        onReady: Some(on_session_ready),
        onActive: Some(on_session_active),
    };
    let mut session = ptr::null_mut();
    let status = unsafe {
        ndk_sys::ACameraDevice_createCaptureSession(
            device,
            output_container,
            &mut session_callbacks,
            &mut session,
        )
    };
    resursi.session = session;
    if !camera_status_uspesan(status) || session.is_null() {
        log::error!("Greška pri kreiranju CaptureSession-a: {:?}", status);
        return;
    }

    let mut requests = [request];
    let mut capture_sequence_id = 0;
    let status = unsafe {
        ndk_sys::ACameraCaptureSession_setRepeatingRequest(
            session,
            ptr::null_mut(),
            requests.len() as i32,
            requests.as_mut_ptr(),
            &mut capture_sequence_id,
        )
    };
    if !camera_status_uspesan(status) {
        log::error!("Greška pri pokretanju repeating request-a: {:?}", status);
        return;
    }

    log::info!("Kamera uspešno pokrenuta i šalje frejmove!");

    // Održavamo ovu nit živom dok god je aplikacija aktivna, jer bi Drop
    // zatvorio `session`, `device` i `reader` i zaustavio kameru!
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

unsafe extern "C" fn on_camera_disconnected(
    _context: *mut c_void,
    _device: *mut ndk_sys::ACameraDevice,
) {
    log::warn!("Kamera je diskonektovana.");
}

unsafe extern "C" fn on_camera_error(
    _context: *mut c_void,
    _device: *mut ndk_sys::ACameraDevice,
    error: i32,
) {
    log::error!("Greška na kamera uređaju: {}", error);
}

unsafe extern "C" fn on_session_closed(
    _context: *mut c_void,
    _session: *mut ndk_sys::ACameraCaptureSession,
) {
    log::info!("CameraCaptureSession zatvoren.");
}

unsafe extern "C" fn on_session_ready(
    _context: *mut c_void,
    _session: *mut ndk_sys::ACameraCaptureSession,
) {
    log::info!("CameraCaptureSession spreman.");
}

unsafe extern "C" fn on_session_active(
    _context: *mut c_void,
    _session: *mut ndk_sys::ACameraCaptureSession,
) {
    log::info!("CameraCaptureSession aktivan.");
}

fn camera_status_uspesan(status: ndk_sys::camera_status_t) -> bool {
    status == ndk_sys::camera_status_t::ACAMERA_OK
}

fn ugao_rotacije_kadra(orijentacija_senzora: i32, rotacija_ekrana: i32) -> Option<u32> {
    if !matches!(orijentacija_senzora, 0 | 90 | 180 | 270)
        || !matches!(rotacija_ekrana, 0 | 90 | 180 | 270)
    {
        return None;
    }

    Some((orijentacija_senzora - rotacija_ekrana).rem_euclid(360) as u32)
}

fn rotacija_ekrana_u_stepenima(app: &AndroidApp) -> jni::errors::Result<i32> {
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&activity_ptr)? };
        let window_manager = env
            .call_method(
                activity.as_ref(),
                jni::jni_str!("getWindowManager"),
                jni::jni_sig!("()Landroid/view/WindowManager;"),
                &[],
            )?
            .l()?;
        let display = env
            .call_method(
                &window_manager,
                jni::jni_str!("getDefaultDisplay"),
                jni::jni_sig!("()Landroid/view/Display;"),
                &[],
            )?
            .l()?;
        let rotation = env
            .call_method(
                &display,
                jni::jni_str!("getRotation"),
                jni::jni_sig!("()I"),
                &[],
            )?
            .i()?;

        Ok(rotation * 90)
    })
}

/// Pronalazi ID prve zadnje kamere na telefonu.
unsafe fn pronadji_zadnju_kameru(manager: *mut ndk_sys::ACameraManager) -> Option<(CString, i32)> {
    const ACAMERA_LENS_FACING_TAG: u32 = 0x0008_0005;
    const ACAMERA_SENSOR_ORIENTATION_TAG: u32 = 0x000e_000e;
    const LENS_FACING_BACK: u8 = 1;

    let mut lista = ptr::null_mut();
    let status = unsafe { ndk_sys::ACameraManager_getCameraIdList(manager, &mut lista) };
    if !camera_status_uspesan(status) || lista.is_null() {
        log::error!("Ne mogu da preuzmem listu kamera: {:?}", status);
        return None;
    }

    let camera_list = unsafe { &*lista };
    let mut zadnja_kamera = None;
    if camera_list.numCameras > 0 && !camera_list.cameraIds.is_null() {
        let camera_ids = unsafe {
            std::slice::from_raw_parts(camera_list.cameraIds, camera_list.numCameras as usize)
        };
        for &camera_id in camera_ids {
            if camera_id.is_null() {
                continue;
            }

            let mut characteristics = ptr::null_mut();
            let status = unsafe {
                ndk_sys::ACameraManager_getCameraCharacteristics(
                    manager,
                    camera_id,
                    &mut characteristics,
                )
            };
            if !camera_status_uspesan(status) || characteristics.is_null() {
                if !characteristics.is_null() {
                    unsafe { ndk_sys::ACameraMetadata_free(characteristics) };
                }
                continue;
            }

            let mut entry = std::mem::MaybeUninit::<ndk_sys::ACameraMetadata_const_entry>::uninit();
            let status = unsafe {
                ndk_sys::ACameraMetadata_getConstEntry(
                    characteristics,
                    ACAMERA_LENS_FACING_TAG,
                    entry.as_mut_ptr(),
                )
            };
            let is_back_camera = if camera_status_uspesan(status) {
                let entry = unsafe { entry.assume_init() };
                if entry.count > 0 {
                    let lens_facing = unsafe { entry.data.u8_ };
                    !lens_facing.is_null() && unsafe { *lens_facing == LENS_FACING_BACK }
                } else {
                    false
                }
            } else {
                false
            };

            let orijentacija_senzora = if is_back_camera {
                unsafe { metadata_i32(characteristics, ACAMERA_SENSOR_ORIENTATION_TAG) }
            } else {
                None
            };
            unsafe { ndk_sys::ACameraMetadata_free(characteristics) };

            if is_back_camera {
                if let Some(orijentacija_senzora) = orijentacija_senzora {
                    let id = CString::new(unsafe { CStr::from_ptr(camera_id) }.to_bytes()).ok();
                    zadnja_kamera = id.map(|id| (id, orijentacija_senzora));
                } else {
                    log::warn!("Zadnjoj kameri nedostaje ACAMERA_SENSOR_ORIENTATION.");
                }
                if zadnja_kamera.is_some() {
                    break;
                }
            }
        }
    }

    unsafe { ndk_sys::ACameraManager_deleteCameraIdList(lista) };
    zadnja_kamera
}

unsafe fn metadata_i32(metadata: *mut ndk_sys::ACameraMetadata, tag: u32) -> Option<i32> {
    let mut entry = std::mem::MaybeUninit::<ndk_sys::ACameraMetadata_const_entry>::uninit();
    let status =
        unsafe { ndk_sys::ACameraMetadata_getConstEntry(metadata, tag, entry.as_mut_ptr()) };
    if !camera_status_uspesan(status) {
        return None;
    }

    let entry = unsafe { entry.assume_init() };
    if entry.count == 0 {
        return None;
    }
    let value = unsafe { entry.data.i32_ };
    if value.is_null() {
        None
    } else {
        Some(unsafe { *value })
    }
}

struct CameraResources {
    manager: *mut ndk_sys::ACameraManager,
    device: *mut ndk_sys::ACameraDevice,
    session: *mut ndk_sys::ACameraCaptureSession,
    request: *mut ndk_sys::ACaptureRequest,
    output_target: *mut ndk_sys::ACameraOutputTarget,
    output_container: *mut ndk_sys::ACaptureSessionOutputContainer,
    output: *mut ndk_sys::ACaptureSessionOutput,
}

impl CameraResources {
    fn new() -> Self {
        Self {
            manager: ptr::null_mut(),
            device: ptr::null_mut(),
            session: ptr::null_mut(),
            request: ptr::null_mut(),
            output_target: ptr::null_mut(),
            output_container: ptr::null_mut(),
            output: ptr::null_mut(),
        }
    }
}

impl Drop for CameraResources {
    fn drop(&mut self) {
        unsafe {
            if !self.session.is_null() {
                ndk_sys::ACameraCaptureSession_close(self.session);
            }
            if !self.request.is_null() {
                ndk_sys::ACaptureRequest_free(self.request);
            }
            if !self.output_target.is_null() {
                ndk_sys::ACameraOutputTarget_free(self.output_target);
            }
            if !self.output_container.is_null() {
                ndk_sys::ACaptureSessionOutputContainer_free(self.output_container);
            }
            if !self.output.is_null() {
                ndk_sys::ACaptureSessionOutput_free(self.output);
            }
            if !self.device.is_null() {
                ndk_sys::ACameraDevice_close(self.device);
            }
            if !self.manager.is_null() {
                ndk_sys::ACameraManager_delete(self.manager);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::ugao_rotacije_kadra;

    #[test]
    fn back_camera_rotation_uses_sensor_and_display_orientation() {
        assert_eq!(ugao_rotacije_kadra(90, 0), Some(90));
        assert_eq!(ugao_rotacije_kadra(270, 0), Some(270));
        assert_eq!(ugao_rotacije_kadra(90, 90), Some(0));
        assert_eq!(ugao_rotacije_kadra(90, 270), Some(180));
    }

    #[test]
    fn rejects_unsupported_camera_or_display_orientation() {
        assert_eq!(ugao_rotacije_kadra(45, 0), None);
        assert_eq!(ugao_rotacije_kadra(90, 45), None);
    }
}
