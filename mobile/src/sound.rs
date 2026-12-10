use jni_legacy::{
    objects::{GlobalRef, JValue},
    JavaVM,
};

pub struct BeepSignal {
    vm: JavaVM,
    tone_generator: GlobalRef,
}

impl BeepSignal {
    pub fn new() -> jni_legacy::errors::Result<Self> {
        let context = ndk_context::android_context();
        let vm = unsafe { JavaVM::from_raw(context.vm().cast())? };
        let tone_generator = {
            let mut env = vm.attach_current_thread()?;
            let tone_generator = env.new_object(
                "android/media/ToneGenerator",
                "(II)V",
                &[JValue::Int(3), JValue::Int(100)],
            )?;
            env.new_global_ref(tone_generator)?
        };

        Ok(Self { vm, tone_generator })
    }

    pub fn beep(&self) {
        let result = self.vm.attach_current_thread().and_then(|mut env| {
            env.call_method(
                &self.tone_generator,
                "startTone",
                "(II)Z",
                &[JValue::Int(24), JValue::Int(120)],
            )?
            .z()
        });

        if let Err(error) = result {
            log::warn!("Ne mogu da pustim zvučni signal skenera: {error}");
        }
    }
}

impl Drop for BeepSignal {
    fn drop(&mut self) {
        if let Ok(mut env) = self.vm.attach_current_thread() {
            let _ = env.call_method(&self.tone_generator, "release", "()V", &[]);
        }
    }
}
