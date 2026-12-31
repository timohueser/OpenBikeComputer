import sys,numpy as np
from PIL import Image
d='../../work/cmp/'; tiles=[]
for i in range(14):
    a,b=(np.asarray(Image.open(f'{d}{n}-{i}.png').convert('RGB')).astype(int) for n in sys.argv[1:3]); e=np.abs(a-b).max(2)>12
    h,w=[x//16*16 for x in e.shape]; c=e[:h,:w].reshape(h//16,16,w//16,16).sum((1,3)); y,x=np.unravel_index(c.argmax(),c.shape); tiles.append((int(c.max()),i,int(x*16),int(y*16)))
    print(i,'over 12: %.4f %%'%(100*e.mean()),'densest 16x16:',c.max(),'of 256 at',x*16,y*16)
tiles.sort(reverse=True); o=Image.new('RGB',(1290,4*324))
for r,(n,i,x,y) in enumerate(tiles[:4]):
    for k,nme in enumerate(sys.argv[1:3]): o.paste(Image.open(f'{d}{nme}-{i}.png').convert('RGB').crop((x-100,y-42,x+100,y+58)).resize((640,320),0),(645*k,324*r))
o.save(d+'worst.png')
