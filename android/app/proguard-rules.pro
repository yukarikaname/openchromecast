# The receiver is called from Rust by JNI name: the native entry points are looked up as
# Java_<package>_<class>_<method>, so the class name and the native methods have to survive R8.
-keep class io.github.yukarikaname.openchromecast.ReceiverService {
    native <methods>;
}
-keep class io.github.yukarikaname.openchromecast.ReceiverPlayer { *; }

# The player's methods are called by name from Rust (load, play, pause, seek, stop, setVolume, setMute);
# keeping the class keeps those names too.

# Media3 and ExoPlayer ship their own consumer rules; nothing further is needed for them.
