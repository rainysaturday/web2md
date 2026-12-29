# Keep the native method names: JNI resolves them as
# Java_com_web2md_Web2Md_<methodName> when `libweb2md.so` is loaded.
-keepclasseswithmembernames,includedescriptorclasses class * {
    native <methods>;
}
