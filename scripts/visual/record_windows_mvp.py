#!/usr/bin/env python3
import atexit,ctypes,json,subprocess,time,uuid,sys
from urllib.request import Request,urlopen
from pathlib import Path
from pywinauto import Application
from pywinauto.keyboard import send_keys
from scenario import post, peer_session, verify_reply
f=json.loads(Path('build/visual-fixtures/windows.json').read_text())
Path('recordings').mkdir(exist_ok=True)
peer=subprocess.Popen([sys.executable,'scripts/visual/secret_peer.py','serve','--fixture','build/visual-fixtures/windows.json'],stdout=open('recordings/windows-secret-peer.log','wb'),stderr=subprocess.STDOUT,creationflags=subprocess.CREATE_NEW_PROCESS_GROUP)
atexit.register(lambda: peer.terminate() if peer.poll() is None else None)
for attempt in range(30):
    if peer.poll() is not None:raise RuntimeError('Secret peer exited; inspect windows-secret-peer.log')
    try:
        with urlopen('http://127.0.0.1:8766/',timeout=1) as response:
            if response.status==200:break
    except Exception:time.sleep(1)
else:raise RuntimeError('Secret peer did not start')

exe=next(p for p in Path('clients/windows').rglob('TEKtalk.exe') if 'Release' in str(p))
app=Application(backend='uia').start(str(exe.resolve()))
window=app.window(title_re='.*TEKtalk.*');window.wait('visible',timeout=40);window.maximize();window.set_focus()
def control(id):
    c=window.child_window(auto_id=id);c.wait('visible enabled',timeout=30);return c.wrapper_object()
def tap(id):control(id).click_input();time.sleep(.9)
def set_toggle(id,value):
    c=control(id)
    if bool(c.iface_toggle.CurrentToggleState)!=value:
        c.set_focus();send_keys('{SPACE}');time.sleep(.7)
    assert bool(c.iface_toggle.CurrentToggleState)==value, 'Toggle state did not change: '+id
def fill(id,text):
    e=control(id);e.click_input();send_keys('^a{BACKSPACE}');send_keys(text.replace('+','{+}').replace('(','{(}').replace(')','{)}'),with_spaces=True,pause=.06);time.sleep(.5)
def visible(text,in_chat=True):
    # A sidebar preview can contain the same text; prove it is in the chat pane.
    scope=window.child_window(auto_id='chat.messages') if in_chat else window
    element=scope.child_window(title=text,control_type='Text')
    element.wait('visible',timeout=30)
    return element.wrapper_object()
Path('recordings').mkdir(exist_ok=True)
record=subprocess.Popen(['ffmpeg','-y','-f','gdigrab','-framerate','15','-draw_mouse','1','-i','desktop','-c:v','libx264','-preset','ultrafast','-crf','24','-pix_fmt','yuv420p','recordings/windows.mp4'],stdin=subprocess.PIPE,stdout=open('recordings/windows-recorder.log','wb'),stderr=subprocess.STDOUT)
complete=False
try:
    time.sleep(2);tap('auth.toggle')
    for id,value in [('auth.phone',f['phone']),('auth.name','MVP Learner'),('auth.password',f['password']),('auth.question',f['question']),('auth.answer',f['answer'])]:fill(id,value)
    time.sleep(1.5);tap('auth.submit')
    # WinUI layout Grids do not expose an automation peer. Measure the actual
    # accessible buttons instead of querying the decorative parent container.
    tabs=[control(id).rectangle() for id in ('tab.Message','tab.AI','tab.Me')]
    assert all(abs(tab.top-tabs[0].top)<=1 for tab in tabs), 'Tabs must share one row'
    assert all(abs(tab.bottom-window.rectangle().bottom)<32 for tab in tabs), 'Tabs must be pinned to the bottom'
    tap('tab.AI');visible('TEK AI',in_chat=False);tap('tab.Me');tap('auth.logout')
    fill('auth.phone',f['phone']);fill('auth.password',f['password']);tap('auth.submit');control('auth.answer');time.sleep(2)
    fill('auth.answer',f['answer']);tap('auth.submit');control('chat.conversation')
    fill('chat.conversation',f['conversation']);fill('chat.recipient',f['peer_id']);fill('chat.draft',f['outgoing']);time.sleep(1.5);tap('chat.send');visible(f['outgoing']);time.sleep(2)
    verify_reply(f);tap('chat.sync');incoming=visible(f['incoming']);outgoing=visible(f['outgoing'])
    assert outgoing.rectangle().left>incoming.rectangle().left, 'Outgoing messages must align right, incoming left'
    fill('chat.draft','Draft preserved across tabs');tap('tab.AI');tap('tab.Me');tap('tab.Message')
    assert control('chat.draft').get_value()=='Draft preserved across tabs'
    visible(f['incoming']);control('history.'+f['conversation']);time.sleep(3)
    set_toggle('chat.secret',True)
    for kind in ('one_to_one','group'):
        conversation=post('/v1/chat/conversations/allocate',{},peer_session(f)['access_token'])['conversation_id'];fill('chat.conversation',conversation)
        if kind=='group':set_toggle('chat.secret.group',True);fill('chat.secret.members',f['peer_id'])
        tap('chat.secret.enable');visible('Secret Chat enabled • hybrid post-quantum suite',in_chat=False)
        outgoing='Encrypted '+kind+' from Windows';incoming='Verified encrypted '+kind+' reply'
        fill('chat.draft',outgoing);tap('chat.send');visible(outgoing)
        with urlopen(Request('http://127.0.0.1:8766/reply',data=json.dumps(dict(conversation_id=conversation,outgoing=outgoing,incoming=incoming)).encode(),headers={'content-type':'application/json'}),timeout=30) as response:
            proof=json.load(response);assert proof['verified'] and proof['kind']==kind
        tap('chat.sync');visible(incoming);tap('chat.sync');visible(outgoing);visible(incoming);time.sleep(2)
    complete=True
finally:
    if record.poll() is None:
        record.communicate(b'q\n',timeout=30)
    if complete:Path('recordings/windows-flow.json').write_text(json.dumps({'platform':'windows','registration':True,'logout':True,'login':True,'verification':True,'sent_and_received_in_ui':True,'secret_one_to_one':True,'secret_group':True,'secret_history_reload':True}))
    else:window.print_control_identifiers(filename='recordings/windows-ui.txt')
