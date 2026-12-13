#!/usr/bin/env python3
"""Build, sign, install and launch the full Rust executable, with no native UI launcher.

Keep optimized debug Rust/SDL products in shared target/ and Xcode products in target/ios.
Verify Cargo UUID, arm64, device/simulator platform, iOS 18 floor and system-only dylibs.
Simulator signing is ad hoc; physical signing uses automatic provisioning and certificate OU,
never a CN suffix. Support both devicectl schemas; choose only paired wired iPhone/iPad devices.
Explicit IOS_DEVICE=simulator selects a booted iOS simulator; ambiguity requires an explicit ID.
Keep unsigned and signed device products separate. Reuse icons/privacy resources, retain the
shipping Swift app and refuse its bundle ID except in the explicit App Store release mode
(`archive --distribution app-store`), which signs with the App Store Connect API key.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PROJECT = ROOT / "packaging/ios/LocalWave.xcodeproj"
BUNDLE_ID = "com.olegpustovit.localwave.rust"
SHIPPING_BUNDLE_ID = "com.olegpustovit.localwave"
TARGETS = {"iphoneos": "aarch64-apple-ios", "iphonesimulator": "aarch64-apple-ios-sim"}


def choose_phone(inventory, requested=None):
    phones = []
    for device in inventory["result"]["devices"]:
        properties = device.get("properties", {})
        hardware = properties.get("hardware", device.get("hardwareProperties", {}))
        connection = properties.get("connection", device.get("connectionProperties", {}))
        if (hardware.get("platform") != "iOS" or hardware.get("deviceType") not in ("iPhone", "iPad")
                or hardware.get("reality") == "simulated" or connection.get("pairingState") != "paired"):
            continue
        udid = hardware.get("udid")
        if not isinstance(udid, str) or not re.fullmatch(r"[A-Za-z0-9-]+", udid):
            continue
        if requested:
            if requested not in (udid, device.get("identifier")):
                continue
        elif connection.get("transportType") != "wired":
            continue
        phones.append(udid)
    if len(phones) != 1:
        if phones:
            raise ValueError("Multiple iOS devices: set IOS_DEVICE to one of " + ", ".join(phones))
        raise ValueError("No paired USB iPhone/iPad found. Connect and unlock it, trust this Mac and enable Developer Mode. "
                         "IOS_DEVICE=simulator explicitly selects a booted simulator.")
    return phones[0]


def choose_simulator(inventory, requested):
    matches = []
    for group in inventory["devices"].values():
        for device in group:
            phone = device.get("deviceTypeIdentifier", "").split(".")[-1].startswith(("iPhone", "iPad"))
            selected = device.get("state") == "Booted" and phone if requested == "simulator" else device.get("udid") == requested
            if device.get("isAvailable") and selected:
                matches.append(device)
    if not matches:
        if requested == "simulator":
            raise ValueError("Boot an iOS simulator in Xcode, or set IOS_DEVICE to its UDID.")
        return None
    if len(matches) != 1:
        raise ValueError("Multiple booted simulators: set IOS_DEVICE to the desired simulator UDID.")
    device = matches[0]
    # simctl also lists watchOS and other runtimes; this app only targets iOS.
    if not device.get("deviceTypeIdentifier", "").split(".")[-1].startswith(("iPhone", "iPad")):
        raise ValueError("Select an iPhone or iPad simulator.")
    return device


def development_teams():
    identities = subprocess.check_output(["security", "find-identity", "-v", "-p", "codesigning"], text=True)
    valid = set(re.findall(r'^\s*\d+\) ([0-9A-F]{40}) "(?:Apple Development|iPhone Developer):', identities, re.M))
    if not valid:
        return set()
    teams = set()
    for kind in ("Apple Development", "iPhone Developer"):
        result = subprocess.run(["security", "find-certificate", "-a", "-c", kind, "-p"], capture_output=True)
        if result.returncode not in (0, 44):
            raise ValueError("Could not read development certificates from the login keychain.")
        for certificate in re.findall(rb"-----BEGIN CERTIFICATE-----.*?-----END CERTIFICATE-----", result.stdout, re.S):
            der = subprocess.check_output(["openssl", "x509", "-outform", "DER"], input=certificate)
            if hashlib.sha1(der).hexdigest().upper() not in valid:
                continue
            subject = subprocess.check_output(["openssl", "x509", "-noout", "-subject", "-nameopt", "sep_multiline"], input=certificate).decode()
            teams.update(re.findall(r"^\s*OU\s*=\s*([A-Z0-9]{10})\s*$", subject, re.M))
    return teams


def choose_team(teams, requested, configured):
    if requested:
        if not re.fullmatch(r"[A-Z0-9]{10}", requested):
            raise ValueError("IOS_TEAM_ID must be a ten-character Apple development team ID.")
        return requested
    if len(teams) == 1:
        return next(iter(teams))
    if configured and (not teams or configured in teams):
        # Xcode can create a missing development certificate for the project's existing team.
        return configured
    if not teams:
        raise ValueError("No development team found. Add your Apple account in Xcode and set IOS_TEAM_ID.")
    raise ValueError("Multiple development teams: set IOS_TEAM_ID to " + ", ".join(sorted(teams)))


def resolve_device(requested):
    if requested:
        simulators = json.loads(subprocess.check_output(["xcrun", "simctl", "list", "devices", "--json"], text=True))
        simulator = choose_simulator(simulators, requested)
        if simulator:
            if simulator["state"] != "Booted":
                subprocess.check_call(["xcrun", "simctl", "boot", simulator["udid"]])
            subprocess.check_call(["xcrun", "simctl", "bootstatus", simulator["udid"], "-b"])
            return "iphonesimulator", simulator["udid"]
    with tempfile.TemporaryDirectory(prefix="localwave-ios-device-") as directory:
        output = Path(directory) / "devices.json"
        subprocess.check_call(["xcrun", "devicectl", "list", "devices", "--timeout", "30", "--json-output", str(output)], stdout=subprocess.DEVNULL)
        return "iphoneos", choose_phone(json.loads(output.read_text()), requested)


def rust_executable(sdk, profile):
    if not (ROOT / "pxui/Cargo.toml").is_file():
        subprocess.check_call(["git", "submodule", "update", "--init", "pxui"])
    target = TARGETS[sdk]
    installed = subprocess.check_output(["rustup", "target", "list", "--installed"], text=True).splitlines()
    if target not in installed:
        subprocess.check_call(["rustup", "target", "add", target])
    build_root = (ROOT / "target").resolve()
    sdl = build_root / f"sdl-{sdk}"
    archive = sdl / "lib/libSDL3.a"
    inputs = [ROOT / "pxui/packaging/build-sdl-ios.sh", ROOT / "pxui/packaging/sdl3.lock"]
    if not archive.is_file() or any(path.stat().st_mtime > archive.stat().st_mtime for path in inputs):
        subprocess.check_call([str(inputs[0]), sdk, str(build_root)])
    print(f"Building full Rust LocalWave ({profile}, {sdk})", flush=True)
    subprocess.check_call(["cargo", "build", "--locked", "-p", "lw_bin", "--bin", "localwave", "--features", "pxui/static",
                           "--target", target] + (["--release"] if profile == "release" else []),
                          env=dict(os.environ, SDL3_DIR=str(sdl), IPHONEOS_DEPLOYMENT_TARGET="18.0", CARGO_TARGET_DIR=str(build_root)))
    return build_root / target / profile / "localwave"


def build(sdk, profile, bundle_id, device=None, team=None):
    binary = rust_executable(sdk, profile)
    configuration = "Release" if profile == "release" else "Debug"
    derived = (ROOT / "target").resolve() / "ios"
    command = ["xcodebuild", "-project", str(PROJECT), "-scheme", "LocalWave", "-configuration", configuration,
               "-sdk", sdk, "-destination", f"id={device}" if device else f"generic/platform={'iOS' if sdk == 'iphoneos' else 'iOS Simulator'}",
               "-destination-timeout", "30", "-derivedDataPath", str(derived),
               f"LOCALWAVE_RUST_EXECUTABLE={binary}", f"PRODUCT_BUNDLE_IDENTIFIER={bundle_id}"]
    if team:
        command += [f"DEVELOPMENT_TEAM={team}", "CODE_SIGN_STYLE=Automatic", "CODE_SIGN_IDENTITY=Apple Development",
                    "-allowProvisioningUpdates", "-allowProvisioningDeviceRegistration"]
    else:
        command += ["CODE_SIGN_IDENTITY=-"] if sdk == "iphonesimulator" else ["CODE_SIGNING_ALLOWED=NO"]
    products = derived / "Build/Products" / f"{configuration}-{sdk}"
    if sdk == "iphoneos" and not team:
        # An unsigned build must not inherit a previous run's signature or provisioning profile.
        products = products.with_name(products.name + "-unsigned")
        command += [f"CONFIGURATION_BUILD_DIR={products}"]
    subprocess.check_call(command + ["build"])
    bundle = products / "LocalWave.app"
    verify_bundle(bundle, binary, sdk, bundle_id, signed=sdk == "iphonesimulator" or team is not None)
    print(f"{'Signed' if sdk == 'iphonesimulator' or team else 'Unsigned'} full Rust app: {bundle}", flush=True)
    return bundle


def api_key_flags():
    """xcodebuild's App Store Connect API key flags, from ASC_KEY_ID / ASC_ISSUER_ID (and ASC_KEY_PATH)."""
    key_id, issuer = os.environ.get("ASC_KEY_ID"), os.environ.get("ASC_ISSUER_ID")
    if not key_id or not issuer:
        raise ValueError("Set ASC_KEY_ID and ASC_ISSUER_ID for App Store signing and upload.")
    path = Path(os.environ.get("ASC_KEY_PATH", Path.home() / ".appstoreconnect/private_keys" / f"AuthKey_{key_id}.p8"))
    if not path.is_file():
        raise ValueError(f"App Store Connect key not found: {path}")
    return ["-authenticationKeyPath", str(path), "-authenticationKeyID", key_id, "-authenticationKeyIssuerID", issuer]


def archive(bundle_id, version, build_number, upload):
    """App Store archive of the release executable, exported for App Store Connect (uploaded when asked)."""
    if not re.fullmatch(r"\d+(\.\d+){1,2}", version) or not re.fullmatch(r"\d+(\.\d+){0,2}", build_number):
        raise ValueError("--marketing-version must be like 1.2.3 and --build-number like 42.")
    configured = re.search(r"^DEVELOPMENT_TEAM\s*=\s*([A-Z0-9]{10})\s*$", (PROJECT.parent / "LocalWave.xcconfig").read_text(), re.M)
    if not configured:
        raise ValueError("packaging/ios/LocalWave.xcconfig has no DEVELOPMENT_TEAM.")
    team, auth = configured[1], api_key_flags()
    binary = rust_executable("iphoneos", "release")
    path = ROOT / "target/ios" / f"LocalWave-{version}-{build_number}.xcarchive"
    subprocess.check_call(["xcodebuild", "-project", str(PROJECT), "-scheme", "LocalWave", "-configuration", "Release",
                           "-sdk", "iphoneos", "-destination", "generic/platform=iOS", "-derivedDataPath", str(ROOT / "target/ios"),
                           "-archivePath", str(path), f"LOCALWAVE_RUST_EXECUTABLE={binary}", f"PRODUCT_BUNDLE_IDENTIFIER={bundle_id}",
                           f"DEVELOPMENT_TEAM={team}", "CODE_SIGN_STYLE=Automatic", f"MARKETING_VERSION={version}",
                           f"CURRENT_PROJECT_VERSION={build_number}", "-allowProvisioningUpdates"] + auth + ["archive"])
    app = path / "Products/Applications/LocalWave.app"
    verify_bundle(app, binary, "iphoneos", bundle_id, signed=True)
    with (app / "Info.plist").open("rb") as stream:
        info = plistlib.load(stream)
    if (info["CFBundleShortVersionString"], info["CFBundleVersion"]) != (version, build_number):
        raise ValueError("The archived app does not carry the requested version and build number.")
    with tempfile.TemporaryDirectory(prefix="localwave-export-") as directory:
        options = Path(directory) / "ExportOptions.plist"
        options.write_bytes(plistlib.dumps({"method": "app-store-connect", "teamID": team, "signingStyle": "automatic",
                                            "destination": "upload" if upload else "export", "uploadSymbols": True,
                                            "manageAppVersionAndBuildNumber": False}))
        export = ROOT / "target/ios" / f"LocalWave-{version}-{build_number}-export"
        # Xcode packages the IPA with rsync from PATH; Homebrew's rsync 3.x rejects its options ("Copy failed").
        system_first = "/usr/bin:/bin:/usr/sbin:/sbin:" + os.environ.get("PATH", "")
        subprocess.check_call(["xcodebuild", "-exportArchive", "-archivePath", str(path), "-exportPath", str(export),
                               "-exportOptionsPlist", str(options), "-allowProvisioningUpdates"] + auth,
                              env=dict(os.environ, PATH=system_first))
    print(f"{'Uploaded' if upload else 'Exported'} {bundle_id} {version} ({build_number}): {export}", flush=True)


def verify_bundle(bundle, binary, sdk, bundle_id, signed):
    with (bundle / "Info.plist").open("rb") as stream:
        info = plistlib.load(stream)
    if info["CFBundleIdentifier"] != bundle_id or info["MinimumOSVersion"] != "18.0" or "audio" not in info.get("UIBackgroundModes", []):
        raise ValueError("Packaged app identity, deployment floor or audio background mode is incorrect.")
    executable = bundle / info["CFBundleExecutable"]
    expected_uuid = subprocess.check_output(["xcrun", "dwarfdump", "--uuid", str(binary)], text=True).splitlines()
    actual_uuid = subprocess.check_output(["xcrun", "dwarfdump", "--uuid", str(executable)], text=True).splitlines()
    if [line.split()[:3] for line in expected_uuid] != [line.split()[:3] for line in actual_uuid] or not actual_uuid:
        raise ValueError("The bundle does not contain the built Rust LocalWave executable.")
    subprocess.check_call(["xcrun", "lipo", "-verify_arch", "arm64", str(executable)])
    platform = "IOS" if sdk == "iphoneos" else "IOSSIMULATOR"
    metadata = subprocess.check_output(["xcrun", "vtool", "-show-build", str(executable)], text=True)
    if not re.search(rf"^\s*platform {platform}$", metadata, re.M) or not re.search(r"^\s*minos 18\.0$", metadata, re.M):
        raise ValueError("The Rust executable has the wrong iOS platform or deployment floor.")
    dependencies = subprocess.check_output(["xcrun", "otool", "-L", str(executable)], text=True).splitlines()[1:]
    if any(not line.strip().startswith(("/System/Library/", "/usr/lib/")) for line in dependencies):
        raise ValueError("The iOS app must statically include pxui/SDL and only link system dylibs.")
    if not (bundle / "PrivacyInfo.xcprivacy").is_file() or not info.get("CFBundleIcons"):
        raise ValueError("The app is missing its privacy manifest or app icon.")
    if signed:
        subprocess.check_call(["codesign", "--verify", "--deep", "--strict", str(bundle)])
    if signed and sdk == "iphoneos" and not (bundle / "embedded.mobileprovision").is_file():
        raise ValueError("The device app has no embedded provisioning profile.")


def main():
    before, separator, application_args = sys.argv[1:], False, []
    if "--" in before:
        split = before.index("--")
        before, application_args, separator = before[:split], before[split + 1:], True
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("build", "run", "archive"))
    parser.add_argument("--profile", choices=("debug", "release"), default="release")
    parser.add_argument("--sdk", choices=TARGETS, help="SDK for build; run chooses the destination SDK", default=os.environ.get("IOS_SDK", "iphoneos"))
    parser.add_argument("--device", default=os.environ.get("IOS_DEVICE"))
    parser.add_argument("--team", help="Development team for a physical device run", default=os.environ.get("IOS_TEAM_ID"))
    parser.add_argument("--bundle-id", default=os.environ.get("IOS_BUNDLE_ID", BUNDLE_ID))
    parser.add_argument("--distribution", choices=("app-store",), help="Release mode for archive: App Store Connect signing")
    parser.add_argument("--marketing-version", help="CFBundleShortVersionString for archive")
    parser.add_argument("--build-number", help="CFBundleVersion for archive; above every uploaded build")
    parser.add_argument("--upload", action="store_true", help="Upload the exported archive to App Store Connect")
    args = parser.parse_args(before)
    release = args.action == "archive"
    if release != (args.distribution == "app-store"):
        parser.error("archive requires --distribution app-store, and --distribution applies only to archive.")
    if release and not (args.marketing_version and args.build_number):
        parser.error("archive requires --marketing-version and --build-number.")
    if args.sdk not in TARGETS:
        parser.error("IOS_SDK must be iphoneos or iphonesimulator.")
    if not re.fullmatch(r"[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)+", args.bundle_id) or (args.bundle_id == SHIPPING_BUNDLE_ID and not release):
        parser.error("Use a separate development bundle ID; the shipping bundle ID is only for archive --distribution app-store.")
    if separator and args.action != "run":
        parser.error("Application arguments after -- require run.")
    if sys.platform != "darwin":
        parser.error("iOS builds require a Mac with full Xcode selected by xcode-select.")
    os.chdir(ROOT)
    if release:
        archive(args.bundle_id, args.marketing_version, args.build_number, args.upload)
        return
    device = team = None
    sdk = args.sdk
    if args.action == "run":
        sdk, device = resolve_device(args.device)
        if sdk == "iphoneos":
            configured = re.search(r"^DEVELOPMENT_TEAM\s*=\s*([A-Z0-9]{10})\s*$", (ROOT / "packaging/ios/LocalWave.xcconfig").read_text(), re.M)
            team = choose_team(development_teams(), args.team, configured[1] if configured else None)
            print(f"Signing for team {team}; destination {device}", flush=True)
    bundle = build(sdk, args.profile, args.bundle_id, device, team)
    if args.action == "run":
        if sdk == "iphonesimulator":
            subprocess.check_call(["xcrun", "simctl", "install", device, str(bundle)])
            subprocess.check_call(["xcrun", "simctl", "launch", "--terminate-running-process", device, args.bundle_id] + application_args)
        else:
            subprocess.check_call(["xcrun", "devicectl", "device", "install", "app", "--device", device, "--timeout", "60", str(bundle)])
            subprocess.check_call(["xcrun", "devicectl", "device", "process", "launch", "--device", device, "--timeout", "30", "--terminate-existing", args.bundle_id, "--"] + application_args)


if __name__ == "__main__":
    try:
        main()
    except (ValueError, KeyError, OSError, subprocess.SubprocessError) as error:
        print(f"LocalWave iOS: {error}", file=sys.stderr)
        sys.exit(1)
