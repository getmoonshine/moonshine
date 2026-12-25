"""Runs DXIL text for a 2x2 quad. Lanes are generators that meet at quad and wave operations."""
import re,struct,math
F=struct.Struct('<f');I=struct.Struct('<I')
def b2f(x): return F.unpack(I.pack(x&0xffffffff))[0]
def f2b(x):
    try: return I.unpack(F.pack(x))[0]
    except OverflowError: return 0x7f800000 if x>0 else 0xff800000
def fr(x):
    try: return F.unpack(F.pack(x))[0]
    except OverflowError: return math.inf if x>0 else -math.inf
def s32(x): x&=0xffffffff; return x-(1<<32) if x>>31 else x
U=0xffffffff
def const(t,ty):
    if t in('undef','poison'): return 0
    if t=='true': return 1
    if t=='false': return 0
    if t=='zeroinitializer' or t=='null': return 0
    if ty=='float':
        if t.startswith('0x'): return struct.unpack('>d',bytes.fromhex(t[2:].rjust(16,'0')))[0]
        return float(t)
    return int(t)&U
def split(a):
    o=[];d=0;c=''
    for ch in a:
        if ch in '({[<': d+=1
        if ch in ')}]>': d-=1
        if ch==',' and d==0: o.append(c.strip()); c=''
        else: c+=ch
    if c.strip(): o.append(c.strip())
    return o
class Prog:
    def __init__(s,path):
        L=open(path).read().split('\n'); i=[k for k,l in enumerate(L) if l.startswith('define void')][0]
        s.blocks={};cur='0';s.blocks[cur]=[]
        for l in L[i+1:]:
            if l=='}': break
            m=re.match(r'^; <label>:(\d+)',l)
            if m: cur=m[1]; s.blocks[cur]=[]; continue
            l=re.sub(r'\s+; .*$','',l).strip()
            if l: s.blocks[cur].append(s.parse(l))
        # input semantics by signature row
        s.inputs=[]
        g=False
        for l in L:
            if l.startswith('; Input signature'): g=True;continue
            if l.startswith('; Output signature'): break
            m=re.match(r'^;\s+(\S+)\s+(\d+)\s+(\S*[xyzw ]*?)\s+(\d+|special)\s+(\S+)\s+(float|uint|int)',l)
            if g and m: s.inputs.append((m[1],int(m[2]),re.sub(' ','',m[3])))
        s.order={b:n for n,b in enumerate(s.blocks)}
        s.inst=sum(len(b) for b in s.blocks.values())
    def parse(s,l):
        d=None
        m=re.match(r'(%[\w.]+) = (.*)',l)
        if m: d=m[1]; l=m[2]
        l=re.sub(r'^tail ','',l)
        op=l.split(' ',1)[0]
        if op=='call':
            m=re.match(r'call (?:fast )?(\S+|%dx\.types\.\S+) @([\w.]+)\((.*)\)(?: #\d+)?$',l)
            args=[]
            for a in split(m[3]):
                p=a.rsplit(' ',1) if '{' not in a else [a.split(' ',1)[0],a.split(' ',1)[1]]
                args.append((p[0],p[1]))
            return (d,'call',m[2],args)
        if op=='br':
            m=re.match(r'br label %(\w+)$',l)
            if m: return (d,'jmp',m[1])
            m=re.match(r'br i1 (\S+), label %(\w+), label %(\w+)',l); return (d,'br',m[1],m[2],m[3])
        if op=='ret': return (d,'ret')
        if op=='switch':
            m=re.match(r'switch i32 (\S+), label %(\w+) \[(.*)\]',l); return (d,'switch',m[1],m[2],re.findall(r'i32 (-?\d+), label %(\w+)',m[3]))
        if op=='phi':
            m=re.match(r'phi (?:fast )?(\S+) (.*)',l); return (d,'phi',m[1],[(v,b) for v,b in re.findall(r'\[ (\S+), %(\w+) \]',m[2])])
        if op=='extractvalue':
            m=re.match(r'extractvalue \S+ (\S+), (\d+)',l); return (d,'ext',m[1],int(m[2]))
        if op=='select':
            m=re.match(r'select (?:fast )?i1 (\S+), (\S+) (\S+), \S+ (\S+)',l); return (d,'sel',m[1],m[2],m[3],m[4])
        if op in('icmp','fcmp'):
            m=re.match(r'\w+ (?:fast )?(\w+) (\S+) (\S+), (\S+)',l); return (d,op,m[1],m[2],m[3],m[4])
        if ' to ' in l:
            m=re.match(r'(\w+) (\S+) (\S+) to (\S+)',l); return (d,'cast',m[1],m[2],m[3],m[4])
        m=re.match(r'(\w+)(?: nuw| nsw| exact| fast)* (\S+) (\S+), (\S+)',l)
        assert m,l
        return (d,'bin',m[1],m[2],m[3],m[4])
TR=None
def mn(a,b): return b if a!=a else a if b!=b else min(a,b)
def mx(a,b): return b if a!=a else a if b!=b else max(a,b)
def div(a,b):
    if b==0: return math.nan if a==0 or a!=a else math.copysign(math.inf,a)*math.copysign(1,b)
    return a/b
def fmul(a,b):
    try: return fr(a*b)
    except OverflowError: return math.inf
def lane(p,env,k,st):
    """st: helper, alive(output kept), out"""
    V={}
    def g(t,ty):
        if t[0]=='%': return V[t]
        return const(t,ty)
    bl='0';prev=None
    while True:
        ins=p.blocks[bl]; ph={}
        for j0,i in enumerate(ins):
            d,o=i[0],i[1]; P0=(p.order[bl],j0)
            if o=='phi':
                for v,b in i[3]:
                    if b==prev: ph[d]=g(v,i[2]); break
                else: raise Exception(('phi',bl,prev))
                continue
            if ph: V.update(ph); ph={}
            st['n']+=1
            if o=='call':
                n=i[2]; a=i[3]
                if not n.startswith('dx.op.'): raise Exception(n)
                c=int(a[0][1]); A=lambda j:g(a[j][1],a[j][0])
                if c==217: r=('bind',)+tuple(int(x) for x in re.findall(r'i(?:32|8) (\d+)',a[1][1]))+(A(2),)
                elif c==218: r=('heap',A(1),A(2))
                elif c==216: r=V[a[1][1]]
                elif c==59: r=env.cb(V[a[1][1]],A(2))
                elif c==139:
                    r=env.raw(V[a[1][1]],A(2),n.endswith('f32'))
                elif c==4: r=env.input(p.inputs[int(a[1][1])],int(a[3][1]),k,n.endswith('i32'))
                elif c in(60,62): r=env.sample(V[a[1][1]],V[a[2][1]],A(3),A(4))
                elif c==5: st['out'][(int(a[1][1]),int(a[3][1]))]=A(4); r=None
                elif c==82:
                    if A(1): st['helper']=1; st['killed']=1
                    r=None
                elif c==221: r=1 if st['helper'] else 0
                elif c==122: r=(yield (P0,'q',A(1)))[A(2)&3]
                elif c==123:
                    q=(yield (P0,'q',A(1))); r=q[k^(1,2,3)[int(a[2][1])]]
                elif c in(83,84,85,86):
                    q=(yield (P0,'q',A(1)))
                    if c==83: r=fr(q[1]-q[0])
                    elif c==84: r=fr(q[2]-q[0])
                    elif c==85: r=fr(q[k|1]-q[k&2])
                    else: r=fr(q[k|2]-q[k&1])
                elif c==118:
                    q=(yield (P0,'w',A(1),st['helper'])); r=q
                elif c==46: r=fr(A(1)*A(2)+A(3)) if not(math.isinf(A(1)) or math.isinf(A(2))) else A(1)*A(2)+A(3)
                elif c in(48,49): r=(A(1)*A(2)+A(3))&U
                elif c in(51,52):
                    w,of,x=A(1)&31,A(2)&31,A(3); r=(x>>of)&((1<<w)-1) if w else 0
                    if c==51 and w and r>>(w-1): r=(r-(1<<w))&U
                elif c==40: r=min(A(1),A(2))
                elif c==39: r=max(A(1),A(2))
                elif c==37: r=max(s32(A(1)),s32(A(2)))&U
                elif c==38: r=min(s32(A(1)),s32(A(2)))&U
                elif c==35: r=mx(A(1),A(2))
                elif c==36: r=mn(A(1),A(2))
                elif c==55: r=fr(sum(A(1+j)*A(4+j) for j in range(3)))
                elif c==54: r=fr(sum(A(1+j)*A(3+j) for j in range(2)))
                elif c==56: r=fr(sum(A(1+j)*A(5+j) for j in range(4)))
                elif c==6: r=abs(A(1))
                elif c==7: x=A(1); r=0.0 if x!=x else min(max(x,0.0),1.0)
                elif c==21:
                    x=A(1); r=math.nan if x!=x else 0.0 if x<-150 else math.inf if x>=128 else fr(2.0**x)
                elif c==22: x=A(1); r=fr(x-math.floor(x)) if math.isfinite(x) else math.nan
                elif c==23: x=A(1); r=-math.inf if x==0 else math.nan if x<0 or x!=x else math.inf if math.isinf(x) else fr(math.log2(x))
                elif c==24: x=A(1); r=math.nan if x<0 or x!=x else fr(math.sqrt(x)) if x<math.inf else x
                elif c==25: x=A(1); r=math.inf if x==0 else math.nan if x<0 or x!=x else fr(1/math.sqrt(x))
                elif c==26: x=A(1); r=float(round(x)) if math.isfinite(x) else x
                elif c==27: x=A(1); r=float(math.floor(x)) if math.isfinite(x) else x
                elif c==29: x=A(1); r=float(math.trunc(x)) if math.isfinite(x) else x
                elif c==131:
                    r=struct.unpack('<e',struct.pack('<H',A(1)&0xffff))[0]
                elif c==32: r=int('{:032b}'.format(A(1))[::-1],2)
                elif c in(8,9,10,11):
                    x=A(1); r=int({8:x!=x,9:math.isinf(x),10:math.isfinite(x),11:math.isfinite(x) and abs(x)>=2**-126}[c])
                else: raise Exception(('op',c,n))
                if TR is not None and c in(23,21,25,36,122,83,84,85,86): TR.append((k,'TRX',c,d,[A(j) for j in range(1,len(a)) if a[j][0]=='float'],r if c!=122 else b2f(r) if isinstance(r,int) else r))
                if d: V[d]=r
            elif o=='ext': V[d]=V[i[2]][i[3]]
            elif o=='sel': V[d]=g(i[4],i[3]) if g(i[2],'i1') else g(i[5],i[3])
            elif o=='icmp':
                a,b=g(i[4],i[3]),g(i[5],i[3]); c=i[2]
                if c[0]=='s': a,b=s32(a),s32(b); c='u'+c[1:]
                V[d]=int({'eq':a==b,'ne':a!=b,'ult':a<b,'ule':a<=b,'ugt':a>b,'uge':a>=b}[c])
            elif o=='fcmp':
                a,b=g(i[4],'float'),g(i[5],'float'); c=i[2]; un=a!=a or b!=b
                q={'eq':a==b,'ne':a!=b and not un,'lt':a<b,'le':a<=b,'gt':a>b,'ge':a>=b}.get(c[1:])
                if TR is not None: TR.append((k,i[2],i[4],round(a,5),i[5],round(b,5)))
                V[d]=int(not un) if c=='ord' else int(un) if c=='uno' else int(bool(q) or (c[0]=='u' and un))
            elif o=='cast':
                c,x=i[2],g(i[4],i[3]); to=i[5]
                if c=='bitcast': V[d]=(f2b(x) if i[3]=='float' and to!='float' else b2f(x) if i[3]!='float' and to=='float' else x)
                elif c=='uitofp': V[d]=fr(float(x))
                elif c=='sitofp': V[d]=fr(float(s32(x)))
                elif c in('fptosi','fptoui'): V[d]=(0 if x!=x else int(max(min(x,4294967295 if c[4]=='u' else 2147483647),0 if c[4]=='u' else -2147483648)))&U
                elif c in('zext',): V[d]=x
                elif c=='sext': V[d]=U if x else 0
                elif c in('trunc',): V[d]=x&((1<<int(to[1:]))-1)
                else: raise Exception(c)
            elif o=='bin':
                c,ty=i[2],i[3]; a,b=g(i[4],ty),g(i[5],ty)
                if c=='fmul': r=fmul(a,b)
                elif c=='fadd': r=fr(a+b)
                elif c=='fsub': r=fr(a-b)
                elif c=='fdiv': r=fr(div(a,b))
                elif c=='add': r=(a+b)&U
                elif c=='sub': r=(a-b)&U
                elif c=='mul': r=(a*b)&U
                elif c=='and': r=a&b
                elif c=='or': r=a|b
                elif c=='xor': r=a^b
                elif c=='shl': r=(a<<(b&31))&U
                elif c=='lshr': r=a>>(b&31)
                elif c=='ashr': r=(s32(a)>>(b&31))&U
                elif c=='udiv': r=a//b if b else U
                elif c=='urem': r=a%b if b else U
                else: raise Exception(c)
                V[d]=r
            elif o=='br': prev,bl=bl,(i[3] if g(i[2],'i1') else i[4])
            elif o=='jmp': prev,bl=bl,i[2]
            elif o=='switch':
                x=g(i[2],'i32'); prev,bl=bl,next((b for v,b in i[4] if int(v)&U==x),i[3])
            elif o=='ret': return
        # (the block's last instruction set bl)
def quad(p,env,helpers=(0,0,0,0)):
    S=[dict(helper=h,killed=0,out={},n=0) for h in helpers]
    G=[lane(p,env,k,S[k]) for k in range(4)]
    w=[None]*4;live=[True]*4
    def adv(k,v):
        try: w[k]=G[k].send(v)
        except StopIteration: live[k]=False; w[k]=None
    for k in range(4): adv(k,None)
    while any(live):
        at=min(w[k][0] for k in range(4) if live[k]); ks=[k for k in range(4) if live[k] and w[k][0]==at]
        if w[ks[0]][1]=='q':
            v=[w[k][2] if k in ks else 0 for k in range(4)]
            for k in ks: S[k]['bad']=S[k].get('bad',0)+(len(ks)<4)
            for k in ks: adv(k,v)
        else:
            act=[k for k in ks if not w[k][3]] or ks; f=w[act[0]][2]
            for k in ks: adv(k,f)
    return S
