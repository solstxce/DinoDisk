# Add project specific ProGuard rules here.
# You can control the set of applied configuration files using the
# proguardFiles setting in build.gradle.
#
# For more details, see
#   http://developer.android.com/guide/developing/tools/proguard.html

# If your project uses WebView with JS, uncomment the following
# and specify the fully qualified class name to the JavaScript interface
# class:
#-keepclassmembers class fqcn.of.javascript.interface.for.webview {
#   public *;
#}

# Uncomment this to preserve the line number information for
# debugging stack traces.
#-keepattributes SourceFile,LineNumberTable

# Keep JNI-invoked Android telemetry & USB self-test helpers
-keep class com.admin.dinodisk.AndroidTelemetry {
    public static java.lang.String collectJson(android.content.Context);
}
-keep class com.admin.dinodisk.UsbSmartReader {
    public static java.lang.String runSelfTest(android.content.Context, java.lang.String, java.lang.String);
}
