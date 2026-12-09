Store material. Only the text is in the tree: it is reviewed and diffed like code. The pixels are
rendered per release and would be stale the day they were committed.

    # 512 icon for the listing
    cargo run --release -- --dump-icon /tmp/icon.png
    sips -z 512 512 /tmp/icon.png --out android/packaging/icon-512.png

    # 1024x500 feature graphic, 1280x720 television banner, 320x180 banner for the manifest
    sips -z 500 500 /tmp/icon.png --out /tmp/mark.png
    sips --padToHeightWidth 500 1024 --padColor 4285F4 /tmp/mark.png \
         --out android/packaging/feature-graphic-1024x500.png
    sips --padToHeightWidth 720 1280 --padColor 0B0E14 /tmp/mark.png \
         --out android/packaging/tv-banner-1280x720.png
    sips -z 360 360 /tmp/icon.png --out /tmp/mark360.png
    sips --padToHeightWidth 360 640 --padColor 4285F4 /tmp/mark360.png \
         --out android/app/src/main/res/drawable-xhdpi/tv_banner.png

Screenshots are captured from a running receiver (`adb exec-out screencap -p`); phone shots go to
packaging/screenshots/phone*.png and are uploaded by publish.py. Television shots need --tv.

    uv run --with google-auth android/publish.py --track internal --status draft
