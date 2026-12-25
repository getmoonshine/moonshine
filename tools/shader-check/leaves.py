import sys,random,math
from dx import *
def run(a,b,jit,cam,N,seed,show=3):
    P=[Prog(a),Prog(b)]; print('instructions in the text:',P[0].inst,P[1].inst)
    R=random.Random(seed); bad=0; kills=0; cov={}; worst={}; cnt=[0,0]; miss=[0,0]
    for q in range(N):
        A,B,C=0x10000,0x20000,0x30000; hi=R.random()<.3
        slots={(A,2752):1,(A,2848):2,(A,288):3,(A,800):4,(A,2272):5,(A,1760):6,(A,1600):7,(B,96):8,(B,jit):9,(B,cam):10,(B,32):11,(C,0):12}
        tab={((t+o)>>5):s for (t,o),s in slots.items()}
        sh={s:R.choice([0,4,8,12]) for s in range(1,13)}; sh[12]=sh[10]=0
        nvol=R.choice([0,0,1,2,3]); obj=R.randrange(0,50); prop=R.randrange(0,40)
        fl=R.choice([0,0,2,16,18]) ; dims=[R.randrange(1,12) for _ in range(3)]
        cam_o=[R.uniform(-50,50) for _ in range(3)]; pos=[R.uniform(-6,6) for _ in range(3)]
        mem={}
        def put(s,o,*v):
            for j,x in enumerate(v): mem[(s,o+4*j)]=x if isinstance(x,int) else f2b(x)
        mat=R.randrange(0,64)*16
        put(1,mat,101,102,103); put(8,20,prop); put(2,prop*48+36,obj|(R.randrange(4)<<16))
        vg=R.choice([1,1,1,0]); fall=R.choice([0.0,1.0,2.0,1.7,0.5,3.0])
        put(3,40,vg); put(3,32,R.choice([0.0,.5,2.0])); put(3,12,fall)
        put(4,obj*76,nvol,*range(nvol)); put(4,obj*76+72,fl)
        for v in range(nvol):
            th=R.uniform(0,6.28); c,s=math.cos(th),math.sin(th)
            mn_=[R.uniform(-4,-.5) for _ in range(3)]; mx_=[R.uniform(.5,4) for _ in range(3)]
            put(5,v*84,R.choice([0x4000,0x4000,U]),c,s,0.0,R.uniform(-5,5),-s,c,0.0,R.uniform(-5,5),0.0,0.0,1.0,R.uniform(-5,5),dims[0]|dims[1]<<10|dims[2]<<20,*mn_,*mx_)
        for j in range(64): put(1,0x4000+4*j,R.getrandbits(32) if R.random()<.8 else 0)
        ge=R.choice([0.0,2.0,.7]); 
        put(12,32,R.uniform(0,1),R.uniform(.5,3)); put(12,132,R.choice([1.0,R.uniform(.2,2)]),R.uniform(-1,1),R.uniform(.8,1.5),R.uniform(0,.6) if False else 0.0)
        put(12,152,R.choice([0,1])); put(12,156,R.choice([0.0,R.uniform(.05,.5)])); put(12,160,ge,R.uniform(.2,1.0)); 
        put(10,192,*cam_o); put(9,68,R.uniform(-1,1),R.uniform(-1,1)); put(11,32,R.choice([0,1]))
        put(6,1568,R.uniform(0,2)); put(6,1512,R.uniform(0,20),R.uniform(.01,.2)); put(6,1520,R.randrange(1<<20)); put(7,608,R.uniform(0,1),0.0,0.0,R.uniform(.7,1.4))
        px=(R.randrange(0,984)*2,R.randrange(0,552)*2); face=R.choice([0,1])
        def rv(n,s=1): return [[R.uniform(-s,s)]*1+[R.uniform(-.05,.05)*s,R.uniform(-.05,.05)*s] for _ in range(n)]
        I={('TEXCOORD',0):rv(4),('TEXCOORD',1):rv(3),('COLOR',3):[[R.uniform(.2,1),0,0]]*4,('TEXCOORD',11):[[p*2+1,R.uniform(-.1,.1),R.uniform(-.1,.1)] for p in pos],
           ('TEXCOORD',2):rv(3),('TEXCOORD',3):rv(3),('TEXCOORD',4):[[c+p,R.uniform(-.02,.02),R.uniform(-.02,.02)] for c,p in zip(cam_o,pos)],('COLOR',1):[[R.random(),0,0] for _ in range(4)],
           ('TEXCOORD',6):[[R.uniform(0,1900),1,0],[R.uniform(0,1100),0,1],[.1,0,0],[R.uniform(.5,3),0,0]]}
        W=R.uniform(.5,30)
        class E:
            def slot(s,h): return h[1]
            def cb(s,h,r): return [0]*8 and tuple({8:A,9:B,10:C,14:mat,17:0}.get(r*4+j,0xdead0000+r*4+j) for j in range(4))
            def raw(s,h,o,f):
                if h[0]=='bind':
                    reg=h[2]
                    if reg==252: v=[(tab[(o//4+j)] if (o//4+j) in tab else 99) for j in range(4)]; v=[(0x80000000|(0x400>>0)) if (x==12 and hi) else x for x in v]
                    elif reg==253: v=[sh.get(o//4+j,0) for j in range(4)]
                    else: raise Exception(h)
                else:
                    sl=h[1]; base=sh.get(sl,0)
                    if sl==606783: sl,base=12,0x4000
                    v=[mem.get((sl,o-base+4*j)) for j in range(4)]
                    for j in range(4):
                        if v[j] is None: v[j]=(o*2654435761+j*97+sl*7919)&0x3f7fffff
                return tuple(b2f(x) if f else x for x in v)
            def input(s,sem,c,k,i):
                n,ix,_=sem; dx,dy=k&1,k>>1
                if n=='SV_Position': return fr([px[0]+dx+.5,px[1]+dy+.5,.3,W][c])
                if n=='SV_IsFrontFace': return U if face and False else face
                if (n,ix)==('TEXCOORD',5): return 7
                a=I[(n,ix)][c]; return fr(a[0]+a[1]*dx+a[2]*dy)
            def sample(s,t,m,u,v):
                z=t[1]*.37+m[1]*.11
                return tuple(fr(.5+.5*math.sin(z+j*1.3+u*(3+j)+v*(2.1-j*.4))) if (t[1],j)!=(101,3) else fr(min(1,.75+.4*math.sin(u*4+v*3))) for j in range(4))
        e=E(); hp=[0,0,0,0]
        if R.random()<.4: hp[R.randrange(4)]=1
        r=[quad(p,e,hp) for p in P]
        for j in (0,1): miss[j]+=sum(l.get('bad',0) for l in r[j])
        for k in range(4):
            if hp[k]: continue
            x,y=r[0][k],r[1][k]; cnt[0]+=x['n'];cnt[1]+=y['n']
            if x['killed']!=y['killed']: bad+=1; 
            if x['killed']!=y['killed'] and bad<=show: print('KILL differs',q,k,x['killed'],y['killed'],'vol',nvol,'flags',fl,'vg',vg,'fall',fall,'graze',ge,'hp',hp,'killed quad',[(r[0][j]['killed'],r[1][j]['killed']) for j in range(4)])
            if x['killed'] or y['killed']: kills+=1; continue
            for key,v in x['out'].items():
                w=y['out'].get(key)
                if w is None: bad+=1; print('missing',key); continue
                d=abs(v-w)/max(1,abs(v)) if v==v and w==w else (0 if v!=v and w!=w else 9)
                if d>worst.get(key,(0,))[0]: worst[key]=(d,v,w,q,k)
                if d>2e-3:
                    bad+=1
                    if bad<=show: print('differs',q,k,key,v,w,'vol',nvol,'flags',fl,'fall',fall,'graze',ge)
    print('quads',N,'pixels killed',kills,'mismatches',bad); print('quad looks with a pixel missing',miss); print('worst',{k:'%.1e (%.5g %.5g)'%v[:3] for k,v in sorted(worst.items())}); print('operations run a pixel: %.0f -> %.0f'%(cnt[0]/(4*N),cnt[1]/(4*N)))
if __name__=='__main__': run(sys.argv[1],sys.argv[2],int(sys.argv[3]),int(sys.argv[4]),int(sys.argv[5]),1)
