"""Puts what belongs to the app next to its program: bundle.py Fotarka.app VERSION iphoneos|iphonesimulator. Needs Pillow for the icons."""
import os, plistlib, shutil, subprocess, sys
from PIL import Image
app, version, sdk = sys.argv[1:4]
top = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
IDENT = "io.github.fotarka-app.phone"

# The middle of the logo, without its round corners: iOS rounds them itself, and there may be nothing behind them.
logo = Image.open(os.path.join(top, "source", "app.ico")).convert("RGBA")
edge = round(logo.width * .066)
logo = logo.crop((edge, edge, logo.width - edge, logo.height - edge))
picture = Image.new("RGB", logo.size, logo.getpixel((logo.width // 2, 2))[:3])
picture.paste(logo, (0, 0), logo)
for name, side in (("AppIcon60x60@2x", 120), ("AppIcon60x60@3x", 180), ("AppIcon76x76@2x~ipad", 152), ("AppIcon83.5x83.5@2x~ipad", 167)):
    picture.resize((side, side), Image.LANCZOS).save(os.path.join(app, name + ".png"))

ask = lambda *a: subprocess.run(["xcrun", "--sdk", sdk, *a], capture_output=True, text=True).stdout.strip()
info = dict(
    CFBundleIdentifier=IDENT, CFBundleName="Fotarka", CFBundleDisplayName="Fotarka", CFBundleExecutable="Fotarka", CFBundlePackageType="APPL", CFBundleInfoDictionaryVersion="6.0",
    CFBundleShortVersionString=version, CFBundleVersion=version, CFBundleDevelopmentRegion="en", LSRequiresIPhoneOS=True, MinimumOSVersion="16.0", UIDeviceFamily=[1, 2],
    CFBundleSupportedPlatforms=["iPhoneOS" if sdk == "iphoneos" else "iPhoneSimulator"], DTPlatformName=sdk, DTPlatformVersion=ask("--show-sdk-version"), DTSDKName=sdk + ask("--show-sdk-version"),
    UIRequiredDeviceCapabilities=["arm64"], UILaunchScreen={},
    UIApplicationSceneManifest=dict(UIApplicationSupportsMultipleScenes=False, UISceneConfigurations={}),
    UISupportedInterfaceOrientations=["UIInterfaceOrientationPortrait", "UIInterfaceOrientationLandscapeLeft", "UIInterfaceOrientationLandscapeRight"],
    **{"UISupportedInterfaceOrientations~ipad": ["UIInterfaceOrientationPortrait", "UIInterfaceOrientationPortraitUpsideDown", "UIInterfaceOrientationLandscapeLeft", "UIInterfaceOrientationLandscapeRight"],
       "CFBundleIcons": dict(CFBundlePrimaryIcon=dict(CFBundleIconFiles=["AppIcon60x60"], CFBundleIconName="AppIcon")),
       "CFBundleIcons~ipad": dict(CFBundlePrimaryIcon=dict(CFBundleIconFiles=["AppIcon60x60", "AppIcon76x76", "AppIcon83.5x83.5"], CFBundleIconName="AppIcon"))},
    CFBundleURLTypes=[dict(CFBundleURLName=IDENT, CFBundleURLSchemes=["fotarka"])],
    NSPhotoLibraryUsageDescription="Fotarka sends the photos and videos that you choose to your own computer, and deletes them here only when you ask it to.",
    NSLocalNetworkUsageDescription="Fotarka looks for your computer on your own network, to send your files there.",
    NSCameraUsageDescription="Fotarka uses the camera only to scan the code that your computer shows.",
    UIBackgroundModes=["processing"], BGTaskSchedulerPermittedIdentifiers=[IDENT + ".sending"],
    ITSAppUsesNonExemptEncryption=False)
with open(os.path.join(app, "Info.plist"), "wb") as f:
    plistlib.dump(info, f, fmt=plistlib.FMT_BINARY)
with open(os.path.join(app, "PkgInfo"), "w") as f:
    f.write("APPL????")
shutil.copy(os.path.join(top, "LICENSE"), app)
# Apple asks every app to say why it uses some functions of the system, and what it collects: nothing.
with open(os.path.join(app, "PrivacyInfo.xcprivacy"), "wb") as f:
    plistlib.dump(dict(NSPrivacyTracking=False, NSPrivacyTrackingDomains=[], NSPrivacyCollectedDataTypes=[], NSPrivacyAccessedAPITypes=[
        dict(NSPrivacyAccessedAPIType="NSPrivacyAccessedAPICategoryFileTimestamp", NSPrivacyAccessedAPITypeReasons=["3B52.1", "C617.1"]),
        dict(NSPrivacyAccessedAPIType="NSPrivacyAccessedAPICategoryDiskSpace", NSPrivacyAccessedAPITypeReasons=["E174.1"])]), f)
