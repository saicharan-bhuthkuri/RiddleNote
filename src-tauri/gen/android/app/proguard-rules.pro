# Keep RiddleNote activity & reflectively registered Tauri plugins intact under R8/ProGuard.
-keepattributes *Annotation*,Signature,SourceFile,LineNumberTable

-keep class com.snauts.riddlenote.MainActivity { *; }
-keep class com.snauts.riddlenote.StatusBarPlugin { *; }
-keep class com.snauts.riddlenote.StoragePermissionPlugin { *; }

-keep @app.tauri.annotation.TauriPlugin class * {
    public <init>(...);
    @app.tauri.annotation.Command public *;
    @app.tauri.annotation.ActivityCallback public *;
    @app.tauri.annotation.PermissionCallback public *;
}

-keep class app.tauri.** { *; }
-keep class kotlin.Metadata { *; }
-dontwarn app.tauri.**
