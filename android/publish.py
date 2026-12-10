#!/usr/bin/env python3
"""Upload the release bundle to Google Play.

    uv run --with google-auth android/publish.py --track internal --notes "first test build"

The upload key signs the bundle; Play re-signs with the app signing key it holds, so this script never touches
a signing key at all - it only needs a service account that the Play Console has given release permission to:

  1. Cloud project -> enable "Google Play Android Developer API";
  2. create a service account, download its JSON key;
  3. Play Console -> Users and permissions -> invite the service account as a release manager;
  4. export GOOGLE_APPLICATION_CREDENTIALS=/path/to/key.json.

The app itself must exist in the console first: the API can publish to a listing, not create one.
"""

import argparse
import json
import os
import sys
import time
import urllib.error
import urllib.request

API = "https://androidpublisher.googleapis.com/androidpublisher/v3/applications"
UPLOAD = "https://androidpublisher.googleapis.com/upload/androidpublisher/v3/applications"
SCOPE = "https://www.googleapis.com/auth/androidpublisher"
HERE = os.path.dirname(os.path.abspath(__file__))
BUNDLE = os.path.join(HERE, "app/build/outputs/bundle/release/app-release.aab")


def call(method, url, token, body=None, data=None, content_type="application/json"):
    payload = data if data is not None else (None if body is None else json.dumps(body).encode())
    request = urllib.request.Request(
        url,
        data=payload,
        method=method,
        headers={"Authorization": f"Bearer {token}", "Content-Type": content_type},
    )
    try:
        with urllib.request.urlopen(request) as response:
            raw = response.read()
            return json.loads(raw) if raw else {}
    except urllib.error.HTTPError as error:
        # Play's own message says which field it did not like; a wrapped one does not, and an empty body is
        # the back end saying nothing at all - which is still worth printing, with the code.
        detail = error.read().decode("utf-8", "replace").strip()
        print(detail or f"HTTP {error.code} {error.reason} on {url}", file=sys.stderr)
        raise


def main():
    parser = argparse.ArgumentParser(description="Upload app-release.aab to Google Play.")
    parser.add_argument("--package", default="io.github.yukarikaname.openchromecast")
    parser.add_argument("--bundle", default=BUNDLE)
    parser.add_argument("--track", default="internal", help="internal, alpha, beta or production")
    parser.add_argument("--notes", default="", help="release notes for en-US")
    parser.add_argument("--status", default="completed", choices=["completed", "draft", "halted", "inProgress"])
    parser.add_argument("--rollout", type=float, default=1.0, help="fraction of users, for inProgress")
    parser.add_argument("--dry-run", action="store_true", help="say what would be uploaded and stop")
    parser.add_argument(
        "--check",
        action="store_true",
        help="only ask Play whether this package is reachable: the token, the invitation, the app entry",
    )
    parser.add_argument(
        "--listing",
        default=os.path.join(HERE, "packaging/listing"),
        help="store text per language; also where the images beside it are found",
    )
    parser.add_argument("--no-listing", action="store_true", help="upload the bundle only")
    parser.add_argument(
        "--tv",
        action="store_true",
        help="also upload the television banner and screenshots (a TV listing is a separate form factor)",
    )
    args = parser.parse_args()

    # A reachability check needs no bundle: it asks whether the app entry can be edited at all.
    if args.check:
        check(args.package, access_token())
        return

    if not os.path.exists(args.bundle):
        sys.exit(f"publish: no bundle at {args.bundle}; run android/release.sh first")
    size = os.path.getsize(args.bundle)
    print(f"publish: {args.bundle} ({size / 1e6:.1f} MB) -> {args.package} / {args.track} / {args.status}")

    if args.status == "inProgress" and not (0 < args.rollout <= 1):
        sys.exit("publish: a staged rollout is a fraction of users, between 0 and 1")
    if args.dry_run:
        print("publish: dry run, nothing sent")
        return
    token = access_token()
    base = f"{API}/{args.package}"

    edit = call("POST", f"{base}/edits", token, {})
    edit_id = edit["id"]
    print(f"publish: edit {edit_id}")

    with open(args.bundle, "rb") as bundle:
        uploaded = call(
            "POST",
            f"{UPLOAD}/{args.package}/edits/{edit_id}/bundles?uploadType=media",
            token,
            data=bundle.read(),
            content_type="application/octet-stream",
        )
    version = uploaded["versionCode"]
    print(f"publish: uploaded version {version}")

    release = {"versionCodes": [str(version)], "status": args.status}
    if args.notes:
        release["releaseNotes"] = [{"language": "en-US", "text": args.notes}]
    if args.status == "inProgress":
        release["userFraction"] = args.rollout
    if not args.no_listing:
        upload_listing(base, edit_id, token, args.listing, args.package, args.tv)

    call("PUT", f"{base}/edits/{edit_id}/tracks/{args.track}", token, {"releases": [release]})
    print(f"publish: assigned to {args.track}")

    # The commit is the one call that must land: everything before it is an edit nobody sees. A dropped
    # connection here costs an entire re-upload, so it is retried rather than reported.
    for attempt in range(3):
        try:
            call("POST", f"{base}/edits/{edit_id}:commit", token, {})
            break
        except urllib.error.URLError as error:
            if attempt == 2:
                raise
            print(f"publish: commit did not answer ({error}); retrying", file=sys.stderr)
            time.sleep(10)
    print("publish: committed")


def access_token():
    """Mint a token for the Publisher API from the service account the environment names."""
    credentials = os.environ.get("GOOGLE_APPLICATION_CREDENTIALS")
    if not credentials:
        sys.exit("publish: set GOOGLE_APPLICATION_CREDENTIALS to the service account's JSON key")
    try:
        from google.auth.transport.requests import Request
        from google.oauth2 import service_account
    except ImportError:
        sys.exit(
            "publish: needs google-auth and requests; run it as "
            "`uv run --with google-auth --with requests android/publish.py ...`"
        )
    account = service_account.Credentials.from_service_account_file(credentials, scopes=[SCOPE])
    account.refresh(Request())
    return account.token


def check(package, token):
    """Say whether the app entry can be edited at all - three separate doors, three different failures."""
    try:
        call("POST", f"{API}/{package}/edits", token, {})
    except urllib.error.HTTPError as error:
        if error.code == 404:
            sys.exit(
                f"publish: {package} is not in the console yet, or the service account has not been invited "
                "to it; either way there is nothing to publish to"
            )
        if error.code in (401, 403):
            sys.exit(f"publish: the service account cannot publish to {package} (HTTP {error.code}); give it "
                     "release permission in the console's Users and permissions")
        raise
    print(f"publish: {package} is reachable, the account may edit it")


def upload_listing(base, edit_id, token, directory, package, television):
    """Store text per language, and the images beside it, in the edit that is about to be committed."""
    if not os.path.isdir(directory):
        print(f"publish: no listing directory at {directory}, skipping")
        return
    for language in sorted(os.listdir(directory)):
        language_dir = os.path.join(directory, language)
        if not os.path.isdir(language_dir):
            continue
        body = {}
        for name, field in (
            ("title", "title"),
            ("short_description", "shortDescription"),
            ("full_description", "fullDescription"),
        ):
            path = os.path.join(language_dir, f"{name}.txt")
            if os.path.exists(path):
                body[field] = open(path, encoding="utf-8").read().strip()
        if body:
            call("PUT", f"{base}/edits/{edit_id}/listings/{language}", token, body)
            print(f"publish: listing {language}")

    packaging = os.path.dirname(directory)
    images = [
        ("en-US", "icon", os.path.join(packaging, "icon-512.png")),
        ("en-US", "featureGraphic", os.path.join(packaging, "feature-graphic-1024x500.png")),
    ]
    # A television listing is its own form factor on Play: it wants a banner and its own screenshots, and the
    # app is not opted into it until those are there. The manifest keeps the leanback entry either way, so a
    # sideloaded build still shows up on a TV.
    if television:
        images.append(("en-US", "tvBanner", os.path.join(packaging, "tv-banner-1280x720.png")))
    screenshots = os.path.join(packaging, "screenshots")
    if os.path.isdir(screenshots):
        for name in sorted(os.listdir(screenshots)):
            if name.startswith("phone"):
                images.append(("en-US", "phoneScreenshots", os.path.join(screenshots, name)))
            elif name.startswith("tv") and television:
                images.append(("en-US", "tvScreenshots", os.path.join(screenshots, name)))
    for language, image_type, path in images:
        if not os.path.exists(path):
            # The listing text is in the tree; the images are rendered per release (see packaging/README.md).
            print(f"publish: no {os.path.basename(path)}, skipping {image_type}")
            continue
        with open(path, "rb") as image:
            call(
                "POST",
                f"{UPLOAD}/{package}/edits/{edit_id}/listings/{language}/{image_type}?uploadType=media",
                token,
                data=image.read(),
                content_type="image/png",
            )
        print(f"publish: image {image_type} <- {os.path.basename(path)}")


if __name__ == "__main__":
    main()
