# build.ps1 in the folder above runs this, after it compiled the engine.
a = Analysis(['app.pyw'], pathex=['.'], datas=[('fka.exe', '.'), ('fotarka-open.exe', '.'), ('fotarka-drag.exe', '.'), ('fotarka_thumbs.dll', '.'), ('app.ico', '.'), ('lightroom', 'lightroom')], hiddenimports=['access', 'backup', 'dnd', 'options', 'watch', 'jobs', 'tools', 'plugin', 'survey', 'first', 'folders', 'sizes', 'small', 'versions'], excludes=['numpy', 'pytest', 'setuptools', 'pip'])
exe = EXE(PYZ(a.pure), a.scripts, exclude_binaries=True, name='Fotarka', icon='app.ico', console=False, upx=False)
COLLECT(exe, a.binaries, a.datas, name='Fotarka', upx=False)
