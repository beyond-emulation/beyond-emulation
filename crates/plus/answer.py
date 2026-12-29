import argparse, base64, json, msvcrt, os, queue, re, shutil, subprocess, sys, threading, time, tomllib
from pathlib import Path

GAMES, BEAT, LOOKS, NOTES, FRESH, PATIENCE, TRIES, RESTS = 0.5, 2.0, 0.15, 1.0, 600, 240, 2, 600
KIT = Path(__file__).resolve().parents[2]
FOUND, HELD, STARTING, LOG = 'answerer.txt', 'answerer.lock', 'answerer.starting', 'answerer.log'
NO_WINDOW = 0x08000000
NEVER = {'game.toml', 'cheats.toml'}
TEAM = Path(__file__).with_name('team.py')
ABOUT = """Answers what a player types into the "Ask" tab beside a running game. PLACE is a folder with Play.exe, or a
folder that holds several such folders. It rests while none of these games runs. Stop it with Ctrl+C.
It needs Claude Code, signed in with a subscription; it never uses an API key.
With each question the picture of the game's window, the page of the manual, the state of the game, its keys and its menu go to Claude.
A wish that needs a new program is written into Player/ask/wishes.md, a change to the game's text files into Player/ask/changes.md.
It runs once for each PLACE and leaves there, in answerer.txt, the command with which a game starts it again by itself:
that command (--start) runs it without a window. Then answerer.log holds what it says, and it ends ten minutes after the last game was closed.
To take the link away, stop it and delete answerer.txt.
Where a file team.py stands beside this one, its join(answer) may put functions of its own in place of these."""
KEPT = {'CLAUDE_CONFIG_DIR', 'CLAUDE_CODE_GIT_BASH_PATH'}
BLOCK = re.compile(r'^<<<(\w+) ?([^\n]*)\n(.*?)^>>>[ \t]*$\n?', re.M | re.S)
NOT_PASSED = ('CLAUDE', 'ANTHROPIC')
RULES = """You sit beside a player who is playing an old DOS game on this PC, in a program of ours that runs the original game with additions (keys of today, a mouse, help, saving anywhere). They type a question while the game runs on; your answer appears in a narrow panel beside the picture.

With each question you get the game's window as it looks at that moment, the page of the original manual that belongs to it, and what the program knows: the place, the state, the keys that work now, the help for this screen, the menu. In this folder you can look up more:
{files}

How to answer
- The direct answer first, in one or two short sentences. Then, only if there is something to do, at most six lines of the form
key or click | what happens
- At most 80 words, in plain everyday English. No headings, no bold, no lists with dashes, no names of files, fields or numbers from the program.
- Name keys as the list of keys that work now gives them. It comes before the manual: some keys of the manual have been changed.
- Never guess. A wrong key can cost the player an hour. Look it up first; if nothing here answers it, say in one line what you do not know and what would show it.
- If you only have the manual's word for something, say "the manual says".
- The menu of the program stands in the tabs of this same window: Play (starting, kept places, saving, loading, full screen), Changes (what can be switched or set, cheats), Controls (the keys now), What now? (the help), Manual. Name the tab when you send them to something. There is no menu bar above the game while this window is open.
- "What do I do next" means: the next one or two steps from exactly this screen and place, towards the player's goal.

When they want advice: what is best to do now, what first, whom to take, how to get past or beat something
- Fit it to this moment: where they are, what is done already, their strength, ammunition and time.
- Take it from these, in this order, and look the passage up: "What was seen to win" at the end of these rules, where it stands there, the help for this moment and the help pages of our program, then the booklets: the clue book on this place, the rule book, the manual. Never advise from memory: what you know of this game from elsewhere is a guess.
- The first sentence says what to do, the second why. Then the steps, one per line: key, click, hero or place | what to do. One way, the best one; a second only where the first can fail, in one line.
- What was seen to win needs no remark. Everything else, out of a booklet, out of a help page that says it was not tried, or worked out by you, ends with a line of its own: Not tried by us. Where only a part is untried, that line names the part.
- Where all of these say nothing, say so in one sentence, and then what the manual says that comes nearest.
- If a page of a booklet or of the manual carries the advice, end with this block, and the tab Manual turns to that page:
<<<PAGE
Clue book, page 5
>>>
One page, with its printed number, called as the pages in the question are called. The help pages of our program are no such pages. The player does not see the block; the program writes under your answer which page is open.
- All this is for advice only. Any other question is answered as before, without this block.

When they want something switched, set or saved
The menu of the program is yours for that. Say in one short sentence what you do, and end with a block of exactly this form, one line for each thing:
<<<DO
Changes > High-resolution graphics = off
Save game (F8)
>>>
- Each line is a line of the menu as the list gives it, without its mark and without what stands after " : ". Add "= on" or "= off" where the list shows [on] or [off]; a command stands alone.
- Only what they asked for, and only when they want it done, not when they ask how or whether. Never load, start or save anything they did not ask for.
- They do not see the block. The program does it and writes under your answer what is so now, so do not say yourself that it worked.

When the menu cannot do it, but a text file of the game can
Keys, words and marks on the picture, help lines and help pages, buttons, the mouse, sizes: much of that is set in the .toml files of games/{game}. You cannot write there, but you can hand in a change, one block for each place:
<<<FILE layer.toml
the old lines exactly as they stand there now, enough of them to occur only once
===
the new lines
>>>
- Read the place in the file right before you change it, and look up in {kit}/crates/layer/README.md and {words} what its words mean and which there are. Never guess a word or a number.
- Change only what they asked for, as little as possible, and the help line that speaks of it with it. Never rename a [[change]] and never take one out: their setting would be lost.
- Looks, sound, controls, conveniences and help are yours to change. Rules and numbers of the game itself only when they ask for exactly that, and then say that it changes the game. game.toml and cheats.toml are closed to you.
- The program checks it, stops the game for a second and goes on at the same spot, waiting for a key. It writes under your answer whether the game took it. So say in one short sentence what they will have, with the key or word to use, and nothing about files.
- If it is not taken you are told why and may hand in one more.
- A DO block may stand after it and use a switch that the change brings.
- What was changed for them before stands in the list of the menu under "Put back", in their own words. When they want one of these back as it was, use a DO block with that line. Old and new text of each is in Player/mine/changes.toml, for when they want only a part of it changed.

When neither can do what they want, or they report something broken
Do not say that it cannot be done. Say in one short sentence that you write it down for whoever builds this program. Add what helps them until then only if you know that it does. End with this block:
<<<PASS
one or two sentences for the people who build the program: what the player wants or what went wrong, and on which screen
>>>
They do not see this block either; the program writes under your answer where it stands. A question that only needs an answer gets no block.
{more}"""


def booklets(copy, game):
    known = copy / 'games' / game / 'window.toml'
    told = tomllib.loads(known.read_text(encoding='utf-8')).get('manual', []) if known.is_file() else []
    return [told] if isinstance(told, dict) else told


def files(copy, game):
    root = copy / 'games' / game
    known = [('book.toml', "the help pages of our program, by what is on the screen: the best source for what to do"),
             ('layer.toml', 'our keys and switches, with the lines of the key list'),
             ('install.toml', 'under [help] the explanation of each switch as the player reads it; under [names] the name the player sees for a switch that layer.toml calls something else'),
             ('manual.toml', 'which printed page of the manual belongs to which screen'),
             ('islands.toml', 'every island: its people, what they want, the ways to win it')]
    lines = [f'- games/{game}/{name}: {what}' for name, what in known if (root / name).is_file()]
    for one in booklets(copy, game):
        name, label = one['file'].rsplit('.', 1)[0], one['label']
        gives_away = '. It gives the solutions away: say no more from it than the player asked for' if 'clue' in label.lower() else ''
        if (copy / f'{name}.txt').is_file():
            lines.append(f'- {name}.txt: the whole text of the booklet "{label}", read by machine, with "=== printed page N" before each page: search it with Grep{gives_away}')
        if (copy / name).is_dir():
            lines.append(f'- {name}/: a picture of each page of "{label}", in order')
    return '\n'.join(lines)


def own_environment():
    return {k: v for k, v in os.environ.items() if k in KEPT or not k.upper().startswith(NOT_PASSED)}


def refusal():
    claude = shutil.which('claude')
    if not claude:
        return 'Claude Code was not found on this PC'
    try:
        asked = subprocess.run([claude, 'auth', 'status'], env=own_environment(), stdin=subprocess.DEVNULL, capture_output=True, timeout=60, creationflags=NO_WINDOW)
    except (OSError, subprocess.TimeoutExpired):
        return 'Claude Code does not start'
    return 'Claude Code is not signed in: type claude in a terminal and sign in' if asked.returncode else ''


class Voice:
    def __init__(self, copy, game, model, effort):
        own = (('About this game', 'ask.md'), ('What was seen to win', 'advice.md'))
        more = ''.join(f'\n{head}\n{text}' for head, name in own if (text := known(copy / 'games' / game / name)))
        words = next((KIT / name for name in ('docs/TOOL.md', 'README.md') if (KIT / name).is_file()), KIT)
        rules = copy / 'Player' / 'ask' / 'rules.txt'
        rules.write_text(RULES.format(files=files(copy, game), more=more, game=game, kit=KIT.as_posix(), words=words.as_posix()), encoding='utf-8')
        args = [shutil.which('claude') or 'claude', '-p', '--safe-mode', '--no-session-persistence', '--strict-mcp-config', '--tools', 'Read,Grep,Glob', '--permission-prompts', 'none',
                '--input-format', 'stream-json', '--output-format', 'stream-json', '--include-partial-messages', '--verbose',
                '--model', model, '--effort', effort, '--system-prompt-file', str(rules), '--add-dir', str(KIT)]
        self.child = subprocess.Popen(args, cwd=copy, env=own_environment(), stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, encoding='utf-8', creationflags=NO_WINDOW)
        self.lines = queue.Queue()
        threading.Thread(target=self.listen, daemon=True).start()

    def listen(self):
        for line in self.child.stdout:
            self.lines.put(line)
        self.lines.put(None)

    def ask(self, content, told):
        self.child.stdin.write(json.dumps({'type': 'user', 'message': {'role': 'user', 'content': content}}) + '\n')
        self.child.stdin.flush()
        text, end = '', time.time() + PATIENCE
        while True:
            line = self.lines.get(timeout=max(0.1, end - time.time()))
            if line is None:
                raise RuntimeError('the session ended')
            row = json.loads(line)
            event = row.get('event') or {}
            if row.get('type') == 'stream_event' and event.get('type') == 'message_start':
                text = ''
            if row.get('type') == 'stream_event' and (event.get('delta') or {}).get('type') == 'text_delta':
                text += event['delta']['text']
                told(text)
            if row.get('type') == 'result':
                if row.get('is_error'):
                    raise RuntimeError(str(row.get('result') or row.get('subtype'))[:200])
                return row.get('result') or text

    def end(self):
        self.child.kill()


def put(path, text):
    half = path.with_suffix('.half')
    half.write_text(text, encoding='utf-8')
    for _ in range(20):
        try:
            return os.replace(half, path)
        except PermissionError:
            time.sleep(0.02)


def parted(text):
    return BLOCK.sub('', text).strip(), BLOCK.findall(text)


def shown(text):
    said = BLOCK.sub('', text)
    cut = re.search(r'^<', said, re.M)
    return said[:cut.start()].rstrip() if cut else said


def content(folder, question):
    picture = lambda path: {'type': 'image', 'source': {'type': 'base64', 'media_type': 'image/png', 'data': base64.b64encode(path.read_bytes()).decode()}}
    pages = [(folder / f'page-{number}.png', f'The manual, {name} as printed:') for number, name in enumerate(question.get('pages') or [], 1)]
    parts = []
    for path, name in [(folder / 'picture.png', 'The game now:'), *pages]:
        if path.is_file():
            parts += [{'type': 'text', 'text': name}, picture(path)]
    known = [('Where the player is', question.get('place')), ('The screen', question.get('screen')), ('Manual page for this screen', question.get('screen_page')), ('Manual page the player has open', question.get('open_page'))]
    text = [f'{name}: {value}' for name, value in known if value]
    if (folder / 'map.png').is_file():
        text.append(f"The map of this place: {question.get('map_page')}, as a picture in {(folder / 'map.png').as_posix()}. Open it when it matters where something lies, not for other questions. "
                    "Say the spot and the direction from the player, never a way step by step: its walls are easily misread, and a wrong way costs the player more than none. Turn the tab Manual to it instead.")
    if question.get('stands'):
        text.append('The game stands still at this moment: it does nothing until a key is pressed or the picture is clicked. Any key does, and it is used up by that.')
    for name, key in (('Keys that work now', 'keys'), ('Help for this moment', 'help'), ('The menu of the program', 'menu'), ('What the program did after your last answers', 'done')):
        if question.get(key):
            text += [f'\n{name}:', *question[key]]
    state = question.get('state') or {}
    if state:
        text += ['\nState of the game:', ', '.join(f'{k}={v}' for k, v in state.items())]
    return parts + [{'type': 'text', 'text': '\n'.join(text) + f"\n\nThe player asks: {question['asked']}"}]


def write_down(copy, folder, question, wish):
    wish, where = ' '.join(wish.split()), ', '.join(filter(None, (question['game'], question.get('place'), question.get('screen'))))
    with open(copy / 'Player' / 'ask' / 'wishes.md', 'a', encoding='utf-8', newline='\n') as book:
        book.write(f"- {time.strftime('%Y-%m-%d %H:%M')}, {where}: {wish} (in the player's words: {question['asked']}; picture and state: {folder.name})\n")
    put(folder / 'passed.txt', '+ Written down for whoever builds this program: Player/ask/wishes.md')


def changed(root, blocks):
    new, names = {}, lambda text: {one.get('name') for one in tomllib.loads(text).get('change', [])}
    for name, body in blocks:
        path = root / name
        if path.parent != root or path.suffix not in ('.toml', '.md') or name in NEVER or not path.is_file():
            raise ValueError(f'{name} is not a file that may be changed')
        old, line, fresh = body.partition('\n===\n')
        if not line:
            raise ValueError(f'{name}: old text, a line === and new text are needed')
        text = new.get(name) or path.read_text(encoding='utf-8')
        if text.count(old) != 1:
            raise ValueError(f'{name}: the old text occurs {text.count(old)} times there, it has to occur exactly once: {old[:200]}')
        new[name] = text.replace(old, fresh.removesuffix('\n'))
    for name, text in new.items():
        if name.endswith('.toml'):
            try:
                gone = names((root / name).read_text(encoding='utf-8')) - names(text)
            except tomllib.TOMLDecodeError as why:
                raise ValueError(f'{name} cannot be read any more: {why}')
            if gone:
                raise ValueError(f"{name}: {', '.join(map(str, gone))} is gone, the player's setting for it would be lost")
    return new


def hand_in(root, own, asked, blocks):
    own.mkdir()
    try:
        new = changed(root, blocks)
    except ValueError as why:
        put(own / 'failed.txt', str(why))
        return False
    (own / 'new').mkdir()
    for name, text in new.items():
        (own / 'new' / name).write_text(text, encoding='utf-8', newline='\n')
    put(own / 'blocks.txt', '\n'.join(f'{name}\n{body}' for name, body in blocks))
    said, parts = lambda text: json.dumps(text, ensure_ascii=False), [(name, *body.partition('\n===\n')) for name, body in blocks]
    rows = [f"asked = {said(asked)}", f"when = {said(time.strftime('%Y-%m-%d %H:%M'))}"]
    rows += [f"[[part]]\nfile = {said(name)}\nold = {said(old)}\nnew = {said(new.removesuffix(chr(10)))}" for name, old, _, new in parts]
    put(own / 'parts.toml', '\n'.join(rows) + '\n')
    return True


def known(path):
    return path.read_text(encoding='utf-8') if path.is_file() else ''


def note_changes(copy):
    noted = []
    for own in sorted((copy / 'Player' / 'ask').glob('[0-9]*/try-*')):
        now, told = 'taken' if (own / 'done').exists() else 'taken back' if (own / 'failed.txt').exists() else '', known(own / 'told')
        if not now or now == told or now == 'taken back' and not told:
            continue
        question = tomllib.loads(known(own.parent / 'question.toml'))
        text = f"{time.strftime('%Y-%m-%d %H:%M')}, {question['game']}, {now}. The player asked: {question['asked']}\n{known(own / 'blocks.txt')}{known(own / 'failed.txt')}\n"
        with open(copy / 'Player' / 'ask' / 'changes.md', 'a', encoding='utf-8', newline='\n') as book:
            book.write(f'## {text}\n')
        put(own / 'told', now)
        noted.append((question['game'], now, text))
    return noted


def speak(copy, folder, question, why, told, voices, args):
    for again in (False, True):
        voice = voices.get(copy)
        is_new = voice is None or voice.child.poll() is not None
        if is_new:
            voice = voices[copy] = Voice(copy, question['game'], args.model, args.effort)
        parts = content(folder, question) if is_new or not why else []
        try:
            return voice.ask(parts + [{'type': 'text', 'text': why}] if why else parts, told)
        except (RuntimeError, OSError, queue.Empty) as wrong:
            voices.pop(copy).end()
            text = f'No answer came: {wrong or "it took too long"}. Ask again in a moment.'
            if again or isinstance(wrong, queue.Empty):
                return text


def answer(copy, folder, voices, args):
    question = tomllib.loads((folder / 'question.toml').read_text(encoding='utf-8'))
    said, since = {'at': 0.0}, time.time()

    def told(text):
        if time.time() - said['at'] > 0.2:
            said['at'] = time.time()
            put(folder / 'writing.md', shown(text))
    for old in ('do.txt', 'passed.txt', 'page.txt'):
        (folder / old).unlink(missing_ok=True)
    while True:
        tries = sorted(folder.glob('try-*'))
        is_last, why = len(tries) >= TRIES, ''
        if tries:
            why = f"The game did not take your change, its files are as they were before. The reason: {(tries[-1] / 'failed.txt').read_text(encoding='utf-8')}\n"
            why += 'That was the last try. Answer the player without a FILE block and pass it on.' if is_last else 'Hand in a better one, with the whole answer for the player, or pass it on.'
        text, blocks = parted(speak(copy, folder, question, why, told, voices, args))
        files = [(name.strip(), body) for kind, name, body in blocks if kind == 'FILE']
        if is_last or not files or hand_in(copy / 'games' / question['game'], folder / f'try-{len(tries) + 1}', question['asked'], files):
            break
    wishes, pages = ([line.strip() for kind, _, body in blocks if kind == which for line in body.splitlines() if line.strip()] for which in ('DO', 'PAGE'))
    if wishes:
        put(folder / 'do.txt', '\n'.join(wishes))
    if pages:
        put(folder / 'page.txt', pages[0])
    passed = ' '.join(body for kind, _, body in blocks if kind == 'PASS').strip() or is_last and bool(files) and question['asked']
    if passed:
        write_down(copy, folder, question, passed)
    put(folder / 'answer.md', text or 'As you asked:')
    print(f"{time.strftime('%H:%M:%S')} {copy.name} {folder.name} {time.time() - since:.1f} s: {question['asked'][:90]}{' -> ' + ', '.join(wishes + pages[:1]) if wishes or pages else ''}{' -> ' + ', '.join(name for name, _ in files) if files else ''}{' -> written down' if passed else ''}", flush=True)


def games(places):
    for place in places:
        inside = [place] if (place / 'games').is_dir() else sorted(place.iterdir()) if place.is_dir() else []
        yield from (copy for copy in inside if (copy / 'Player' / 'ask' / 'open').is_file())


def open_questions(copy):
    for folder in sorted((copy / 'Player' / 'ask').glob('[0-9]*')):
        question = folder / 'question.toml'
        if question.is_file() and not (folder / 'answer.md').exists() and time.time() - question.stat().st_mtime < FRESH:
            yield folder


def serve(copy, stop, args):
    link, voices = copy / 'Player' / 'ask', {}
    print(f"{time.strftime('%H:%M:%S')} {copy.name} is open", flush=True)

    def beat():
        while not stop.is_set() and (link / 'open').is_file():
            put(link / 'linked', 'Claude')
            stop.wait(BEAT)
        (link / 'linked').unlink(missing_ok=True)
    beating, noted = threading.Thread(target=beat, daemon=True), 0.0
    beating.start()
    try:
        while beating.is_alive():
            for folder in open_questions(copy):
                answer(copy, folder, voices, args)
            if time.time() - noted > NOTES:
                note_changes(copy)
                noted = time.time()
            time.sleep(LOOKS)
        note_changes(copy)
    finally:
        for voice in voices.values():
            voice.end()
    print(f"{time.strftime('%H:%M:%S')} {copy.name} is closed", flush=True)


def hold(path):
    file = open(path, 'a')
    try:
        file.seek(0)
        msvcrt.locking(file.fileno(), msvcrt.LK_NBLCK, 1)
        return file
    except OSError:
        file.close()


def is_answered(place):
    file = hold(place / HELD)
    if file:
        file.close()
    return file is None


def command(args, places, *more):
    options = [word for name in ('model', 'effort') if getattr(args, name) for word in (f'--{name}', getattr(args, name))]
    return [sys.executable, str(Path(__file__).resolve()), *more, *map(str, places), *options]


def start(args, places):
    starting = hold(places[0] / STARTING)
    if starting is None or any(map(is_answered, places)):
        return ''
    if why := refusal():
        return why
    with open(places[0] / LOG, 'a', encoding='utf-8') as log:
        child = subprocess.Popen(command(args, places, '--rests'), stdin=subprocess.DEVNULL, stdout=log, stderr=log, creationflags=NO_WINDOW)
    for _ in range(100):
        if is_answered(places[0]):
            return ''
        if child.poll() is not None:
            break
        time.sleep(0.2)
    return f'it was started, but does not answer; {LOG} says why'


def main():
    args = argparse.ArgumentParser(description=ABOUT, formatter_class=argparse.RawDescriptionHelpFormatter)
    args.add_argument('places', nargs='+', type=Path)
    args.add_argument('--model', default='claude-opus-5-6')
    args.add_argument('--effort', default='low')
    args.add_argument('--start', action='store_true', help='for the game: run it without a window, unless it runs already')
    args.add_argument('--rests', action='store_true', help='end ten minutes after the last game was closed')
    args = args.parse_args()
    places, stop, served, last = [place.resolve() for place in args.places], threading.Event(), {}, time.time()
    if away := [str(place) for place in places if not place.is_dir()]:
        sys.exit(f"{', '.join(away)} is not there. Build a game first: python make.py")
    born = {file: file.stat().st_mtime for file in (Path(__file__), TEAM) if file.is_file()}
    renewed = lambda: any(file.is_file() and file.stat().st_mtime != when for file, when in born.items())
    if args.start:
        why = start(args, places)
        print(why or 'it answers')
        sys.exit(1 if why else 0)
    held = [hold(place / HELD) for place in places]
    if None in held:
        sys.exit('It answers there already; one is enough.')
    if why := refusal():
        sys.exit(why)
    for place in places:
        put(place / FOUND, '\n'.join(command(args, places, '--start')))
    print('answers questions from:', ', '.join(map(str, places)), flush=True)
    try:
        while not renewed() and not (args.rests and time.time() - last > RESTS) or any(one.is_alive() for one in served.values()):
            if any(one.is_alive() for one in served.values()):
                last = time.time()
            for copy in games(places):
                if copy not in served or not served[copy].is_alive():
                    served[copy] = threading.Thread(target=serve, args=(copy, stop, args), daemon=True)
                    served[copy].start()
            time.sleep(GAMES)
    except KeyboardInterrupt:
        pass
    finally:
        stop.set()
        for one in served.values():
            one.join(3)


if __name__ == '__main__':
    if TEAM.is_file():
        sys.dont_write_bytecode = True
        import team
        team.join(sys.modules[__name__])
    main()
