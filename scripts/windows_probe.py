"""Run the shipped desktop app hidden with an isolated DB. Does not inject keyboard input or foreground any window."""
from current_build import build_dir
import ctypes,datetime,json,os,pathlib,subprocess,tempfile,time
root=pathlib.Path(__file__).resolve().parents[1]; exe=pathlib.Path(os.environ.get("DORELAY_QA_DIST",str(build_dir(root))))/"dorelay.exe"
u=ctypes.WinDLL("user32",use_last_error=True)
def hotkey_free():
    ok=u.RegisterHotKey(None,0x53a1,0x0001|0x0002|0x4000,0x20)
    if ok:u.UnregisterHotKey(None,0x53a1)
    return bool(ok)
with tempfile.TemporaryDirectory(prefix="dorelay-live-") as tmp:
    db=pathlib.Path(tmp)/"isolated.db";env={**os.environ,"DORELAY_DB":str(db)}
    pre=hotkey_free()
    si=subprocess.STARTUPINFO();si.dwFlags|=subprocess.STARTF_USESHOWWINDOW;si.wShowWindow=0
    p=subprocess.Popen([str(exe),"--background"],env=env,startupinfo=si)
    try:
        until=time.monotonic()+12
        while time.monotonic()<until and not(db.exists() and not hotkey_free()) and p.poll() is None:time.sleep(.2)
        assert p.poll() is None,("desktop exited",p.returncode)
        assert db.exists(),"isolated database not initialized"
        held=not hotkey_free()
        time.sleep(12) # allow startup to settle before taking the idle sample
        # Query only the process we just launched, not any other windows or processes.
        ps="$p=Get-Process -Id "+str(p.pid)+";$s=$p.TotalProcessorTime.TotalMilliseconds;$w=$p.WorkingSet64;$a=$p.PrivateMemorySize64;Start-Sleep -Seconds 5;$p.Refresh();[pscustomobject]@{cpu_ms=[math]::Round($p.TotalProcessorTime.TotalMilliseconds-$s,1);working_set_bytes=$w;private_bytes=$a}|ConvertTo-Json -Compress"
        stats=json.loads(subprocess.check_output(["powershell","-NoProfile","-Command",ps],encoding="utf-8").strip())
        print(json.dumps({"background_alive":True,"isolated_db":True,"hotkey_available_before":pre,"hotkey_held_during":held,"idle_sample_seconds":5,"sample":stats},ensure_ascii=True))
    finally:
        if p.poll() is None:p.terminate()
        p.wait(timeout=5)
    print("hotkey_available_after_exit",hotkey_free())
