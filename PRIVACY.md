# Privacy policy — OpenCast Receiver

Last updated: 2026-12-09

OpenCast Receiver turns an Android device into a Google Cast receiver: a phone on the same network
can play media on it. This page says what the app does with data. It is short because the app does
very little.

## What the app does not do

- No account, no sign-in, no profile.
- No analytics, no crash reporting, no advertising, no third-party SDKs that phone home.
- No telemetry of any kind. Nothing is sent to the developer.

## What the app handles

**The local network.** To be discoverable, the app advertises itself over mDNS
(`_googlecast._tcp`) and accepts TLS connections on port 8009 from devices on the same network.
The name it advertises is the device model plus the app name; you can see it in the cast picker.

**Media you cast.** When a sender plays something, it sends the app a media URL, a title and
similar metadata. The app plays that URL and shows the title in its window and in the notification.
The stream is fetched from wherever the sender said it is — the app does not route it through any
server of ours, and it does not keep a history of what was played. The state exists only while the
app runs.

**Cover art.** If the sender supplies artwork, the app downloads that image from the URL the sender
gave, to show it.

**Notification.** While the receiver runs, a notification shows what is playing and offers play/pause.
It is a foreground-service notification; the app cannot run the receiver without it.

## What is stored

The app's own settings - the receiver's name, whether it starts with the device - and one random id,
made on first start, that lets a sender recognise this receiver again. The id is announced on the
local network and says nothing about the device or its owner. No history, no cache of what was played,
no cookies.

## What is shared

Nothing is shared with the developer or with third parties. Data goes between your device and the
sender on your local network, and between your device and the media host the sender named — exactly
as if you had opened that link yourself.

## Permissions, and why each exists

- **Internet, network state, Wi-Fi state, multicast** — to advertise on the local network and to
  receive a cast.
- **Foreground service (connected device, media playback)** — to keep receiving while the app is in
  the background, and to keep playing audio.
- **Notifications** — to show the receiver notification. Without it the foreground service has
  nothing to display.
- **Appear on top** — optional, and off until you allow it: to open the window when a cast has a
  picture. Nothing is drawn over other apps.
- **Wake lock** — to keep the network alive while something is playing, and to turn the screen on for a
  cast with a picture if you allowed "Appear on top".

There is no access to camera, microphone, contacts, location, files or the clipboard.

## Children

The app is not directed at children and collects nothing from anyone.

## Changes

If this policy changes, the change appears in this file's history:
https://github.com/yukarikaname/openchromecast/commits/main/PRIVACY.md

## Contact

Open an issue at https://github.com/yukarikaname/openchromecast/issues