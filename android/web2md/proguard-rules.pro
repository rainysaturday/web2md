# Keep the native method names for both development and release builds of the
# sample app (the AAR ships the same rule through consumer-rules.pro).
-keepclasseswithmembernames,includedescriptorclasses class * {
    native <methods>;
}
