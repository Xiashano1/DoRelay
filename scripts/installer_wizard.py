"""Add a native, per-user install-location wizard with an optional desktop link."""
def configure(product, elem, guid, install, td, feature, menu_component, cleaner):
    key = r'Software\DoRelay\Installer'
    # AppSearch uses separate properties, so /i ... INSTALLFOLDER= never gets overwritten.
    for prop, name in [('DORELAY_LAST_DIR', 'InstallDir'), ('DORELAY_LAST_LINK', 'DesktopSelection')]:
        p = elem(product, 'Property', Id=prop, Secure='yes')
        elem(p, 'RegistrySearch', Id='Find'+name, Root='HKCU', Key=key,
             Name=name, Type='raw', Win64='yes')
    for prop in ('INSTALLFOLDER', 'DESKTOP_SHORTCUT', 'DORELAY_UI_CHOSEN'):
        elem(product,'Property', Id=prop, Secure='yes')
    elem(product,'SetProperty', Id='INSTALLFOLDER', Value='[DORELAY_LAST_DIR]', Before='CostInitialize', Sequence='both').text = 'DORELAY_LAST_DIR AND NOT INSTALLFOLDER AND ACTION <> "ADMIN"'
    elem(product,'SetProperty', Id='DESKTOP_SHORTCUT', Value='1', Before='CostInitialize', Sequence='both').text = 'DORELAY_LAST_LINK = "X1" AND NOT DESKTOP_SHORTCUT AND NOT DORELAY_UI_CHOSEN AND ACTION <> "ADMIN"'
    elem(product,'SetProperty', Id='ARPINSTALLLOCATION', Value='[INSTALLFOLDER]', After='CostFinalize', Sequence='execute').text = 'NOT (REMOVE~="ALL") AND ACTION <> "ADMIN"'
    prefs=elem(install,'Component',Id='InstallerPrefs',Guid=guid('prefs-1'),Win64='yes')
    elem(prefs,'RegistryValue',Root='HKCU',Key=key,Name='InstallDir',Type='string',Value='[INSTALLFOLDER]',KeyPath='yes')
    elem(prefs,'RegistryValue',Root='HKCU',Key=key,Name='DesktopSelection',Type='string',Value='X[DESKTOP_SHORTCUT]')
    elem(feature,'ComponentRef',Id='InstallerPrefs')
    desktop=elem(td,'Directory',Id='DesktopFolder')
    sc=elem(desktop,'Component',Id='DesktopShortcut',Guid=guid('desktop-shortcut-1'),Win64='yes',Transitive='yes')
    elem(sc,'Condition').text='DESKTOP_SHORTCUT = "1"'
    elem(sc,'Shortcut',Id='DesktopDoRelay',Name='DoRelay',Description='DoRelay',Target='[INSTALLFOLDER]dorelay.exe',WorkingDirectory='INSTALLFOLDER')
    elem(sc,'RegistryValue',Root='HKCU',Key=key,Name='DesktopLink',Type='integer',Value='1',KeyPath='yes')
    elem(feature,'ComponentRef',Id='DesktopShortcut')
    elem(product,'Property',Id='WIXUI_INSTALLDIR',Value='INSTALLFOLDER')
    elem(product,'UIRef',Id='WixUI_InstallDir')
    ui=elem(product,'UI')
    dlg=elem(ui,'Dialog',Id='DoRelayChoices',Width='370',Height='270',Title='[ProductName] 安装向导')
    def ctl(id,t,x,y,w,h,**a):
        return elem(dlg,'Control',Id=id,Type=t,X=str(x),Y=str(y),Width=str(w),Height=str(h),**a)
    ctl('Header','Text',15,11,340,16,Transparent='yes',NoPrefix='yes',Text='{\\WixUI_Font_Title}快捷方式')
    ctl('Intro','Text',15,33,340,18,Text='选择如何打开 DoRelay。')
    ctl('TopLine','Line',0,53,370,0)
    ctl('Desktop','CheckBox',20,73,325,18,Property='DESKTOP_SHORTCUT',CheckBoxValue='1',Text='在桌面创建 DoRelay 快捷方式(&D)')
    ctl('Help','Text',30,99,320,38,Text='无论是否勾选，都可以从开始菜单打开 DoRelay。任务与设置保存在用户数据目录，不受安装位置影响。')
    ctl('LocationLabel','Text',20,157,330,12,Text='程序将安装到：')
    ctl('Location','Text',20,173,330,38,NoPrefix='yes',Text='[INSTALLFOLDER]')
    ctl('BottomLine','Line',0,234,370,0)
    def button(id,x,label,**kw):
        return ctl(id,'PushButton',x,243,56,17,Text=label,**kw)
    def pub(parent,event,value,order=1,cond='1'):
        elem(parent,'Publish',Event=event,Value=value,Order=str(order)).text=cond
    pub(button('Back',180,'上一步(&B)'),'NewDialog','InstallDirDlg')
    nxt=button('Next',236,'下一步(&N)',Default='yes')
    elem(nxt,'Publish',Property='DORELAY_UI_CHOSEN',Value='1',Order='1').text='1'
    pub(nxt,'NewDialog','VerifyReadyDlg',2)
    pub(button('Cancel',304,'取消',Cancel='yes'),'SpawnDialog','CancelDlg')
    # Windows Installer runs the last matching NewDialog when multiple rows publish it.
    elem(ui,'Publish',Dialog='InstallDirDlg',Control='Next',Event='NewDialog',Value='DoRelayChoices',Order='10').text='WIXUI_DONTVALIDATEPATH OR WIXUI_INSTALLDIR_VALID="1"'
    elem(ui,'Publish',Dialog='VerifyReadyDlg',Control='Back',Event='NewDialog',Value='DoRelayChoices',Order='10').text='NOT Installed'

    # Windows Settings may run an MSI with reduced or no UI. Publish one explicit
    # per-user entry for the full wizard; unattended removal intentionally keeps data.
    elem(product,'Property',Id='ARPSYSTEMCOMPONENT',Value='1')
    arp=r'Software\Microsoft\Windows\CurrentVersion\Uninstall\DoRelay'
    for name,typ,val in [
        ('DisplayName','string','[ProductName]'),('Publisher','string','[Manufacturer]'),
        ('DisplayVersion','string','[ProductVersion]'),('DisplayIcon','string','[INSTALLFOLDER]dorelay.exe,0'),
        ('InstallLocation','string','[INSTALLFOLDER]'),('NoModify','integer','1'),('NoRepair','integer','1'),
        ('UninstallString','string','"[System64Folder]msiexec.exe" /x [ProductCode] /qf'),
        ('QuietUninstallString','string','"[System64Folder]msiexec.exe" /x [ProductCode] /qn')]:
        elem(prefs,'RegistryValue',Root='HKCU',Key=arp,Name=name,Type=typ,Value=val)
    elem(menu_component,'Shortcut',Id='RemoveDoRelay',Name='卸载 DoRelay',Target='[System64Folder]msiexec.exe',
         Arguments='/x [ProductCode] /qf',Description='卸载 DoRelay 并选择是否保留数据')
    rem=elem(ui,'Dialog',Id='DoRelayRemoveData',Width='370',Height='270',Title='卸载 [ProductName]')
    def rc(id,t,x,y,w,h,**a):
        return elem(rem,'Control',Id=id,Type=t,X=str(x),Y=str(y),Width=str(w),Height=str(h),**a)
    rc('Title','Text',15,12,335,18,NoPrefix='yes',Text='{\\WixUI_Font_Title}卸载后要保留任务和设置吗？')
    rc('TopLine','Line',0,46,370,0)
    rc('Kept','Text',20,63,330,34,Text='默认只卸载程序，保留个人数据。下次安装时可以继续使用原来的任务和设置。')
    rc('Delete','CheckBox',20,107,325,20,Property='DORELAY_DELETE_ON_UNINSTALL',CheckBoxValue='1',Text='同时删除当前任务数据库和设置（不含备份）')
    rc('Details','Text',30,136,322,60,Text='仅在你主动勾选、卸载成功并点击“完成”后，才会再次询问。取消最终确认不会删除数据。独立备份始终保留。')
    rc('Line','Line',0,234,370,0)
    nxt=rc('Remove','PushButton',228,243,64,17,Text='继续卸载(&U)',Default='yes')
    elem(nxt,'Publish',Property='DoRelayConfirmUI',Value='1',Order='1').text='1'
    elem(nxt,'Publish',Property='WixUI_InstallMode',Value='Remove',Order='2').text='1'
    pub(nxt,'EndDialog','Return',3)
    pub(rc('Cancel','PushButton',304,243,56,17,Text='取消',Cancel='yes'),'SpawnDialog','CancelDlg')
    seq=elem(product,'InstallUISequence')
    # /x preselects REMOVE=ALL. The stock ResumeDlg misleadingly says Install;
    # explicit ordering also lets the maintenance Remove button reach our dialog.
    elem(seq,'Show',Dialog='MaintenanceWelcomeDlg',Sequence='1280').text='Installed AND NOT RESUME AND NOT Preselected AND NOT PATCH'
    elem(seq,'Show',Dialog='WelcomeDlg',Sequence='1281').text='NOT Installed OR PATCH'
    elem(seq,'Show',Dialog='ResumeDlg',Sequence='1282').text='Installed AND (RESUME OR Preselected) AND NOT REMOVE~="ALL"'
    elem(seq,'Show',Dialog='DoRelayRemoveData',Sequence='1290').text='Installed AND REMOVE~="ALL" AND NOT UPGRADINGPRODUCTCODE AND UILevel=5'
    # Run in the interactive client's session, only after ExecuteAction successfully
    # returned (ExitDialog). No deferred elevated process or shell command.
    elem(product,'Binary',Id='DoRelayRemovalHelper',SourceFile=str(cleaner))
    elem(product,'CustomAction',Id='ConfirmDataRemoval',BinaryKey='DoRelayRemovalHelper',ExeCommand='--uninstall-data',Execute='immediate',Return='check',Impersonate='yes')
    elem(ui,'Publish',Dialog='ExitDialog',Control='Finish',Event='DoAction',Value='ConfirmDataRemoval',Order='1').text='DoRelayConfirmUI="1" AND DORELAY_DELETE_ON_UNINSTALL="1" AND Installed AND REMOVE~="ALL" AND UILevel=5'
