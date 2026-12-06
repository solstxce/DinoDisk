-keep class com.admin.dinodisk.MainActivity {
    private native void nativeOnTrimMemory();
}
-keep class com.admin.dinodisk.AndroidTelemetry {
    public static java.lang.String collectJson(android.content.Context);
    public static java.lang.String listVolumesJson(android.content.Context);
    public static java.lang.String getSafeInsetsDp(android.content.Context);
    public static boolean ensureStoragePermission(android.content.Context);
    public static boolean isPowerSaveMode(android.content.Context);
    public static byte[] fetchUrlBytes(java.lang.String, java.lang.String);
}
-keep class com.admin.dinodisk.UsbSmartReader {
    public static java.lang.String runSelfTest(android.content.Context, java.lang.String, java.lang.String);
}
