import os,plistlib,shutil,subprocess,sys
B=os.path.dirname(os.path.abspath(__file__)); T=B+'/target/release'; N='BrowserHost'; app=f'{B}/{N}.app'
def make(path,exe,src,ui):
    os.makedirs(path+'/Contents/MacOS',exist_ok=True)
    plistlib.dump({'CFBundleExecutable':exe,'CFBundleIdentifier':'dev.trial.browserhost'+('.helper' if ui else ''),'CFBundleName':exe,'CFBundlePackageType':'APPL','CFBundleVersion':'1','CFBundleShortVersionString':'1','LSUIElement':True,'LSMinimumSystemVersion':'12.0','LSEnvironment':{'MallocNanoZone':'0'}},open(path+'/Contents/Info.plist','wb'))
    shutil.copy(src,f'{path}/Contents/MacOS/{exe}')
make(app,N,T+'/browser-host',False)
F=app+'/Contents/Frameworks'; os.makedirs(F,exist_ok=True)
fw=F+'/Chromium Embedded Framework.framework'
if not os.path.exists(fw): subprocess.run(['cp','-Rc',B+'/cef/Release/Chromium Embedded Framework.framework',fw],check=True)
for k in ['',' (GPU)',' (Renderer)',' (Plugin)',' (Alerts)']:
    n=N+' Helper'+k; make(f'{F}/{n}.app',n,T+'/browser-helper',True)
subprocess.run(['codesign','--force','--deep','--sign','-',app],check=True)
