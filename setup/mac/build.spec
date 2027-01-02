# app.py in this folder runs this.
import os
at = lambda *p: os.path.join(os.environ["FOTARKA_TOP"], *p)
made = os.environ["FOTARKA_MADE"]  # the folder with the engine, the icon and the licenses
version = os.environ["FOTARKA_VERSION"]
a = Analysis([at("source", "app.pyw")], pathex=[at("source")], binaries=[(os.path.join(made, "fka"), ".")], datas=[(at("source", "app.ico"), "."), (os.path.join(made, "licenses"), "licenses")],
             hiddenimports=["mac", "mac_dnd", "unix"], excludes=["dnd", "linux", "linux_dnd", "numpy", "pytest", "setuptools", "pip"])
exe = EXE(PYZ(a.pure), a.scripts, exclude_binaries=True, name="Fotarka", console=False, upx=False)
files = COLLECT(exe, a.binaries, a.datas, name="Fotarka", upx=False)
why = "Fotarka packs, restores and checks the files you choose here."
BUNDLE(files, name="Fotarka.app", icon=os.path.join(made, "Fotarka.icns"), bundle_identifier="io.github.fotarka-app.fotarka", version=version, info_plist=dict(
    CFBundleDisplayName="Fotarka", NSHumanReadableCopyright="Free software: GPL-3.0", LSApplicationCategoryType="public.app-category.photography", LSMinimumSystemVersion=os.environ["FOTARKA_OLDEST"],
    NSRequiresAquaSystemAppearance=False, LSMultipleInstancesProhibited=False,
    NSDesktopFolderUsageDescription=why, NSDocumentsFolderUsageDescription=why, NSDownloadsFolderUsageDescription=why, NSRemovableVolumesUsageDescription=why, NSNetworkVolumesUsageDescription=why,
    UTExportedTypeDeclarations=[dict(UTTypeIdentifier="io.github.fotarka-app.fka", UTTypeDescription="Packed photo, video or folder", UTTypeConformsTo=["public.data"],
                                     UTTypeTagSpecification={"public.filename-extension": ["fka", "arwz"]})],
    CFBundleDocumentTypes=[dict(CFBundleTypeName="Packed photo, video or folder", CFBundleTypeRole="Editor", LSHandlerRank="Owner", LSItemContentTypes=["io.github.fotarka-app.fka"]),
                           # the others can be dropped on the icon, and Fotarka is never the first choice for them
                           dict(CFBundleTypeName="Photos, videos and folders", CFBundleTypeRole="Viewer", LSHandlerRank="None", LSItemContentTypes=["public.image", "public.movie", "public.folder", "public.data"])]))
