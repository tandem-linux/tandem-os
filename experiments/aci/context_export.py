from pathlib import Path
from base64 import b64encode
import argparse,json
here=Path(__file__).resolve().parent
arg=argparse.ArgumentParser()
arg.add_argument('--app',type=Path,default=here.parents[1]/"apps"/"desktop")
assets=arg.parse_args().app/'assets'
template=(here/'context.template').read_text()
for key,name in [('LIGHT','wallpaper-light.jpg'),('DARK','wallpaper-dark.jpg'),('ICON','icons/notes.png')]:
    template=template.replace('__'+key+'__',b64encode((assets/name).read_bytes()).decode())
for key,name in [('REG','regression.json'),('BOX','sandbox-report.json')]:
    template=template.replace('__'+key+'__',json.dumps(json.loads((here/name).read_text())).replace('<','\\u003c'))
(here/'tandem-context.html').write_text(template)
