//! The library that the Android app loads. `GameActivity` calls
//! `android_main`, and the Java classes `MainActivity`, `SaveActivity`, and
//! `FilesProvider` call the `Java_` functions.

#[cfg(target_os = "android")]
mod files;

#[cfg(target_os = "android")]
mod android {
    use std::ffi::c_void;
    use std::os::fd::BorrowedFd;

    use jni::errors::ThrowRuntimeExAndDefault;
    use jni::objects::{JClass, JString};
    use jni::{Env, EnvUnowned};
    use vale_app::android::AndroidApp;

    #[unsafe(no_mangle)]
    fn android_main(app: AndroidApp) {
        vale_app::android::run(app);
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_vale_app_MainActivity_nativeSetInsets(
        _env: *mut c_void,
        _this: *mut c_void,
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    ) {
        vale_app::android::set_insets(left, top, right, bottom);
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_vale_app_MainActivity_nativeSetKeyboard(
        _env: *mut c_void,
        _this: *mut c_void,
        height: i32,
    ) {
        vale_app::android::set_keyboard(height);
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_vale_app_MainActivity_nativeBack(
        _env: *mut c_void,
        _this: *mut c_void,
    ) {
        vale_app::android::press_back();
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_vale_app_MainActivity_nativeLowMemory(
        _env: *mut c_void,
        _this: *mut c_void,
    ) {
        vale_app::android::low_memory();
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_vale_app_MainActivity_nativePicked<'l>(
        mut env: EnvUnowned<'l>,
        _class: JClass<'l>,
        fd: i32,
        name: JString<'l>,
        mime: JString<'l>,
    ) {
        env.with_env(|env| -> jni::errors::Result<()> {
            let (name, mime) = (text(env, &name)?, text(env, &mime)?);
            // SAFETY: Java closes the file after this call.
            let file = unsafe { BorrowedFd::borrow_raw(fd) };
            vale_app::android::import_picked(file, name.as_deref(), mime.as_deref());
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_vale_app_MainActivity_nativePickFailed<'l>(
        mut env: EnvUnowned<'l>,
        _class: JClass<'l>,
        error: JString<'l>,
    ) {
        env.with_env(|env| -> jni::errors::Result<()> {
            let error = text(env, &error)?;
            vale_app::android::end_pick(error.as_deref());
            Ok(())
        })
        .resolve::<ThrowRuntimeExAndDefault>()
    }

    #[unsafe(no_mangle)]
    extern "system" fn Java_dev_vale_app_SaveActivity_nativeEnded(
        _env: *mut c_void,
        _class: *mut c_void,
        saved: bool,
    ) {
        vale_app::android::end_save(saved);
    }

    /// The text of a Java string. `None`: the string is null.
    fn text(env: &Env, string: &JString) -> jni::errors::Result<Option<String>> {
        if string.is_null() {
            return Ok(None);
        }
        string.try_to_string(env).map(Some)
    }
}
