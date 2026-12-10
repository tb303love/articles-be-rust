use std::{thread, time::Duration};

use jni::{
    objects::{JObject, JObjectArray, JString, JValue},
    refs::Global,
    vm::JavaVM,
};
use slint::android::AndroidApp;

const CAMERA_PERMISSION: &str = "android.permission.CAMERA";
const CAMERA_PERMISSION_REQUEST_CODE: i32 = 1;

pub fn sacekaj_dozvolu_za_kameru(app: &AndroidApp) -> bool {
    match ima_dozvolu_za_kameru(app) {
        Ok(true) => return true,
        Ok(false) => {}
        Err(error) => {
            log::error!("Ne mogu da proverim CAMERA dozvolu: {error}");
            return false;
        }
    }

    let app_za_zahtev = app.clone();
    app.run_on_java_main_thread(Box::new(move || {
        match ima_dozvolu_za_kameru(&app_za_zahtev) {
            Ok(true) => {}
            Ok(false) => {
                if let Err(error) = zatrazi_dozvolu_za_kameru(&app_za_zahtev) {
                    log::error!("Ne mogu da zatražim CAMERA dozvolu: {error}");
                }
            }
            Err(error) => log::error!("Ne mogu da proverim CAMERA dozvolu: {error}"),
        }
    }));

    loop {
        match ima_dozvolu_za_kameru(app) {
            Ok(true) => return true,
            Ok(false) => thread::sleep(Duration::from_millis(250)),
            Err(error) => {
                log::error!("Ne mogu da proverim CAMERA dozvolu: {error}");
                return false;
            }
        }
    }
}

fn ima_dozvolu_za_kameru(app: &AndroidApp) -> jni::errors::Result<bool> {
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&activity_ptr)? };
        let permission = env.new_string(CAMERA_PERMISSION)?;
        let permission_object = JObject::from(permission);
        let granted = env
            .call_method(
                activity.as_ref(),
                jni::jni_str!("checkSelfPermission"),
                jni::jni_sig!("(Ljava/lang/String;)I"),
                &[JValue::Object(&permission_object)],
            )?
            .i()?;

        Ok(granted == 0)
    })
}

fn zatrazi_dozvolu_za_kameru(app: &AndroidApp) -> jni::errors::Result<()> {
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) };
    vm.attach_current_thread(|env| {
        let activity_ptr = app.activity_as_ptr() as jni::sys::jobject;
        let activity = unsafe { env.as_cast_raw::<Global<JObject>>(&activity_ptr)? };
        let permission = env.new_string(CAMERA_PERMISSION)?;
        let permissions = JObjectArray::<JString>::new(env, 1, &permission)?;

        env.call_method(
            activity.as_ref(),
            jni::jni_str!("requestPermissions"),
            jni::jni_sig!("([Ljava/lang/String;I)V"),
            &[
                JValue::Object(permissions.as_ref()),
                JValue::Int(CAMERA_PERMISSION_REQUEST_CODE),
            ],
        )?;
        Ok(())
    })
}
