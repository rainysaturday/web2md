//! Android's native host resolver, exposed through JNI.
//!
//! This module deliberately calls `java.net.InetAddress` instead of accepting a
//! Kotlin callback object. That avoids storing a global Java reference and lets
//! the resolver work on arbitrary Rust blocking threads: each call attaches the
//! current thread to the JVM and detaches it again when the call is complete.

use crate::dns::{set_host_resolver, HostResolver};
use jni::objects::{JObject, JObjectArray, JString, JValue};
use jni::{JNIEnv, JavaVM};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

pub(crate) fn install(env: &mut JNIEnv) -> Result<(), String> {
    let vm = env
        .get_java_vm()
        .map_err(|error| format!("could not obtain the Java VM: {error}"))?;
    set_host_resolver(Arc::new(AndroidResolver { vm }));
    Ok(())
}

struct AndroidResolver {
    vm: JavaVM,
}

impl HostResolver for AndroidResolver {
    fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
        let mut attached = self
            .vm
            .attach_current_thread()
            .map_err(|error| format!("could not attach to the Java VM: {error}"))?;
        let env = &mut *attached;
        let result = resolve_with_env(env, host, port);
        // Do not leave a Java exception pending on a thread that may be reused
        // by the HTTP client. The error has already been converted to a Rust
        // error message by the helper below when one was available.
        if env.exception_check().unwrap_or(false) {
            let _ = env.exception_clear();
        }
        result
    }
}

fn resolve_with_env(env: &mut JNIEnv, host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    let host_string = env
        .new_string(host)
        .map_err(|error| format!("could not create a Java host string: {error}"))?;
    let result = env.call_static_method(
        "java/net/InetAddress",
        "getAllByName",
        "(Ljava/lang/String;)[Ljava/net/InetAddress;",
        &[JValue::Object(host_string.as_ref())],
    );
    // The host string is only needed for this call. Delete it explicitly so
    // lookups made on an already-attached Kotlin thread do not accumulate
    // local references until that thread returns to Java.
    let _ = env.delete_local_ref(host_string);
    let array_object = match result {
        Ok(value) => value.l().map_err(|error| {
            format!("Android DNS returned a non-object result for {host}: {error}")
        })?,
        Err(error) => {
            return Err(java_exception(
                env,
                &format!("Android DNS resolution failed for {host}: {error}"),
            ));
        }
    };
    if array_object.is_null() {
        return Err(format!("Android DNS returned null for {host}"));
    }
    let array = JObjectArray::from(array_object);
    let length = env
        .get_array_length(&array)
        .map_err(|error| format!("could not inspect Android DNS results: {error}"))?;
    let mut addresses = Vec::with_capacity(length as usize);

    for index in 0..length {
        let address_object = env
            .get_object_array_element(&array, index)
            .map_err(|error| format!("could not read an Android DNS result: {error}"))?;
        if address_object.is_null() {
            continue;
        }
        let address_string = match env.call_method(
            &address_object,
            "getHostAddress",
            "()Ljava/lang/String;",
            &[],
        ) {
            Ok(value) => value.l().map_err(|error| {
                format!("Android InetAddress returned a non-string address: {error}")
            })?,
            Err(error) => {
                return Err(java_exception(
                    env,
                    &format!("could not read an Android IP address for {host}: {error}"),
                ));
            }
        };
        let _ = env.delete_local_ref(address_object);
        let address = {
            let string = JString::from(address_string);
            let java_string = env
                .get_string(&string)
                .map_err(|error| format!("could not read an Android IP address: {error}"))?;
            let address = java_string.to_string_lossy().into_owned();
            drop(java_string);
            let _ = env.delete_local_ref(JObject::from(string));
            address
        };

        // Android may append a scope to link-local IPv6 addresses (for
        // example `fe80::1%wlan0`). Rust's IpAddr parser does not accept that
        // suffix; ordinary DNS answers do not have it.
        let ip_text = address.split('%').next().unwrap_or(&address);
        let ip = ip_text.parse::<IpAddr>().map_err(|error| {
            format!("Android returned an invalid IP address '{address}' for {host}: {error}")
        })?;
        addresses.push(SocketAddr::new(ip, port));
    }
    let _ = env.delete_local_ref(JObject::from(array));

    if addresses.is_empty() {
        Err(format!("Android DNS returned no addresses for {host}"))
    } else {
        Ok(addresses)
    }
}

/// Convert a pending Java exception into a Rust error and clear it.
fn java_exception(env: &mut JNIEnv, fallback: &str) -> String {
    if !env.exception_check().unwrap_or(false) {
        return fallback.to_string();
    }
    let exception = env.exception_occurred().ok();
    let _ = env.exception_clear();
    let Some(exception) = exception else {
        return fallback.to_string();
    };
    let message = env
        .call_method(exception, "toString", "()Ljava/lang/String;", &[])
        .ok()
        .and_then(|value| value.l().ok())
        .and_then(|object| {
            let string = JString::from(object);
            env.get_string(&string)
                .ok()
                .map(|value| value.to_string_lossy().into_owned())
        });
    match message {
        Some(message) => format!("{fallback}: {message}"),
        None => fallback.to_string(),
    }
}
