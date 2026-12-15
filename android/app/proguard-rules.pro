# protobuf-javalite uses reflection on generated message fields.
-keep class * extends com.google.protobuf.GeneratedMessageLite { *; }

# ML Kit (Google code scanner) discovers its components by class name from
# manifest meta-data and builds them reflectively; R8 full mode strips or
# renames them, crashing GmsBarcodeScanning.getClient().
-keep class * implements com.google.firebase.components.ComponentRegistrar { <init>(); }
-keep class com.google.mlkit.** { *; }
-keep class com.google.android.gms.internal.mlkit_code_scanner.** { *; }
