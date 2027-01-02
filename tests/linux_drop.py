"""drop.py TITLE PATH...: drops files on the window with this title, as a file manager does (XDND version 5)"""
import ctypes as c, os, sys, time
from urllib.parse import quote
x=c.CDLL("libX11.so.6"); L=c.c_ulong; P=c.c_void_p
for n,r,a in (("XOpenDisplay",P,[c.c_char_p]),("XDefaultRootWindow",L,[P]),("XInternAtom",L,[P,c.c_char_p,c.c_int]),("XCreateSimpleWindow",L,[P,L,c.c_int,c.c_int,c.c_uint,c.c_uint,c.c_uint,L,L]),
 ("XSetSelectionOwner",c.c_int,[P,L,L,L]),("XSendEvent",c.c_int,[P,L,c.c_int,c.c_long,P]),("XNextEvent",c.c_int,[P,P]),("XPending",c.c_int,[P]),("XFlush",c.c_int,[P]),
 ("XChangeProperty",c.c_int,[P,L,L,L,c.c_int,c.c_int,c.c_char_p,c.c_int]),("XFetchName",c.c_int,[P,L,P]),("XQueryTree",c.c_int,[P,L,P,P,P,P]),
 ("XGetWindowProperty",c.c_int,[P,L,L,c.c_long,c.c_long,c.c_int,L]+[P]*5),("XTranslateCoordinates",c.c_int,[P,L,L,c.c_int,c.c_int,P,P,P]),("XGetGeometry",c.c_int,[P,L]+[P]*7)):
    f=getattr(x,n); f.restype,f.argtypes=r,a
class Msg(c.Structure): _fields_=[("type",c.c_int),("serial",L),("send",c.c_int),("d",P),("window",L),("kind",L),("format",c.c_int),("l",c.c_long*5)]
class Req(c.Structure): _fields_=[("type",c.c_int),("serial",L),("send",c.c_int),("d",P),("owner",L),("requestor",L),("selection",L),("target",L),("property",L),("time",L)]
class Ans(c.Structure): _fields_=[("type",c.c_int),("serial",L),("send",c.c_int),("d",P),("requestor",L),("selection",L),("target",L),("property",L),("time",L)]
class Ev(c.Union): _fields_=[("type",c.c_int),("m",Msg),("r",Req),("a",Ans),("pad",c.c_long*24)]
d=x.XOpenDisplay(None); root=x.XDefaultRootWindow(d); A=lambda n:x.XInternAtom(d,n.encode(),0)
def aware(w):
    t,f,n,b,p=L(),c.c_int(),L(),L(),P(); x.XGetWindowProperty(d,w,A("XdndAware"),0,1,0,0,c.byref(t),c.byref(f),c.byref(n),c.byref(b),c.byref(p)); return n.value>0
found=[]
def walk(w,named,depth=0):
    s=c.c_char_p(); x.XFetchName(d,w,c.byref(s)); named=named or (s.value or b"").decode("utf-8","replace").endswith(sys.argv[1])
    if named and aware(w): found.append(w)
    a,b,k,m=L(),L(),c.POINTER(L)(),c.c_uint()
    if depth<5 and x.XQueryTree(d,w,c.byref(a),c.byref(b),c.byref(k),c.byref(m)):
        for i in range(m.value): walk(k[i],named,depth+1)
walk(root,False)
if not found: sys.exit("no window that takes files")
to=found[0]; g,px,py=L(),c.c_int(),c.c_int(); ww,hh,bb,dd=c.c_uint(),c.c_uint(),c.c_uint(),c.c_uint(); q=L()
x.XGetGeometry(d,to,c.byref(q),c.byref(px),c.byref(py),c.byref(ww),c.byref(hh),c.byref(bb),c.byref(dd)); x.XTranslateCoordinates(d,to,root,ww.value//2,hh.value//2,c.byref(px),c.byref(py),c.byref(g))
me=x.XCreateSimpleWindow(d,root,-9,-9,1,1,0,0,0); x.XSetSelectionOwner(d,A("XdndSelection"),me,0)
data="".join("file://"+quote(os.fsencode(os.path.abspath(p)))+"\r\n" for p in sys.argv[2:]).encode()
def send(name,*l):
    e=Ev(); e.m.type=33; e.m.window=to; e.m.kind=A(name); e.m.format=32
    for i,v in enumerate((me,*l)): e.m.l[i]=v
    x.XSendEvent(d,to,0,0,c.byref(e)); x.XFlush(d)
uri=A("text/uri-list"); send("XdndEnter",5<<24,uri,0,0); move=lambda n: send("XdndPosition",0,px.value+n<<16|py.value+n,0,A("XdndActionCopy")); moves=1; move(0)
end=time.time()+6; dropped=False
while time.time()<end:
    if not x.XPending(d): time.sleep(.01); continue
    e=Ev(); x.XNextEvent(d,c.byref(e))
    if e.type==33 and e.m.kind==A("XdndStatus"):
        if dropped: continue
        if not e.m.l[1]&1 and moves<8: time.sleep(.05); move(moves); moves+=1; continue  # a mouse moves all the time, and some versions of tkdnd only say yes the second time
        print("accepts:",bool(e.m.l[1]&1),"after",moves,flush=True); dropped=True; send("XdndDrop",0,0,0)
    elif e.type==30:
        ok=e.r.target==uri; x.XChangeProperty(d,e.r.requestor,e.r.property,e.r.target,8,0,data,len(data)) if ok else None
        r=Ev(); r.a.type=31; r.a.requestor,r.a.selection,r.a.target,r.a.property,r.a.time=e.r.requestor,e.r.selection,e.r.target,e.r.property if ok else 0,e.r.time; x.XSendEvent(d,e.r.requestor,0,0,c.byref(r)); x.XFlush(d)
    elif e.type==33 and e.m.kind==A("XdndFinished"): print("finished"); break
else: print("no end was said")
