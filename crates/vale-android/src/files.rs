//! The native methods of the Java class `dev.vale.app.FilesProvider`. An
//! error becomes a `FileNotFoundException`, which Android gives to the other
//! app.

use std::error::Error;
use std::path::{Path, PathBuf};

use jni::errors::ThrowRuntimeExAndDefault;
use jni::objects::{JClass, JLongArray, JObjectArray, JString};
use jni::strings::JNIString;
use jni::sys::jboolean;
use jni::{Env, EnvUnowned, jni_str};
use vale_app::android;
use vale_app::documents::{Documents, Kind};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn run<'l, T: Default>(mut env: EnvUnowned<'l>, f: impl FnOnce(&mut Env<'l>) -> Result<T>) -> T {
    env.with_env(|env| -> jni::errors::Result<T> {
        match f(env) {
            Ok(value) => Ok(value),
            Err(e) => {
                if !env.exception_check() {
                    let class = jni_str!("java/io/FileNotFoundException");
                    env.throw_new(class, JNIString::from(e.to_string()))?;
                }
                Ok(T::default())
            }
        }
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

fn documents() -> Result<&'static Documents> {
    Ok(android::documents().ok_or("the documents did not start")?)
}

fn path_text(path: &Path) -> Result<&str> {
    Ok(path.to_str().ok_or("the path is not text")?)
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_vale_app_FilesProvider_nativeStart<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    dir: JString<'l>,
) {
    run(env, |env| {
        android::start_documents(PathBuf::from(dir.try_to_string(env)?))?;
        Ok(())
    })
}

/// The IDs of the documents.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_vale_app_FilesProvider_nativeList<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
) -> JObjectArray<'l, JString<'l>> {
    run(env, |env| {
        let ids = documents()?.list()?;
        let array = JObjectArray::<JString>::new(env, ids.len(), JString::null())?;
        for (at, id) in ids.iter().enumerate() {
            // Each element frees its reference, so a long list fits.
            let id = env.new_string(id)?;
            array.set_element(env, at, &id)?;
            env.delete_local_ref(id);
        }
        Ok(array)
    })
}

/// The kind, the size, and the time of the last change of a document. Kind 0
/// is `WORLD` of the Java class.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_vale_app_FilesProvider_nativeFind<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: JString<'l>,
) -> JLongArray<'l> {
    run(env, |env| {
        let document = documents()?.find(&id.try_to_string(env)?)?;
        let kind = match document.kind {
            Kind::World { open: false } => 0,
            Kind::World { open: true } => 1,
            Kind::Log => 2,
            Kind::Trace => 3,
        };
        let array = JLongArray::new(env, 3)?;
        let values = [kind, document.size as i64, document.modified as i64];
        array.set_region(env, 0, &values)?;
        Ok(array)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_vale_app_FilesProvider_nativeCreate<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    name: JString<'l>,
) -> JString<'l> {
    run(env, |env| {
        let id = documents()?.create(&name.try_to_string(env)?)?;
        Ok(env.new_string(id)?)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_vale_app_FilesProvider_nativeRename<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: JString<'l>,
    name: JString<'l>,
) -> JString<'l> {
    run(env, |env| {
        let (id, name) = (id.try_to_string(env)?, name.try_to_string(env)?);
        let id = documents()?.rename(&id, &name)?;
        Ok(env.new_string(id)?)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_vale_app_FilesProvider_nativeDelete<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: JString<'l>,
) {
    run(env, |env| {
        documents()?.delete(&id.try_to_string(env)?)?;
        Ok(())
    })
}

/// The path of a copy of the document. The caller removes the copy.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_vale_app_FilesProvider_nativeRead<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: JString<'l>,
) -> JString<'l> {
    run(env, |env| {
        let path = documents()?.read(&id.try_to_string(env)?)?;
        Ok(env.new_string(path_text(&path)?)?)
    })
}

/// The path of the file for a write.
#[unsafe(no_mangle)]
extern "system" fn Java_dev_vale_app_FilesProvider_nativeStartWrite<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: JString<'l>,
    keep: jboolean,
) -> JString<'l> {
    run(env, |env| {
        let path = documents()?.start_write(&id.try_to_string(env)?, keep)?;
        Ok(env.new_string(path_text(&path)?)?)
    })
}

#[unsafe(no_mangle)]
extern "system" fn Java_dev_vale_app_FilesProvider_nativeEndWrite<'l>(
    env: EnvUnowned<'l>,
    _class: JClass<'l>,
    id: JString<'l>,
    path: JString<'l>,
    complete: jboolean,
) {
    run(env, |env| {
        let (id, path) = (id.try_to_string(env)?, path.try_to_string(env)?);
        documents()?.end_write(&id, Path::new(&path), complete)?;
        Ok(())
    })
}
