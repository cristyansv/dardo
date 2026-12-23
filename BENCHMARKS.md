# Benchmarks

All of it was measured on one MacBook with an M3 Max and macOS 27, in December
2026, with release builds. Models answer over the internet, so their times change
from hour to hour: programs and models that are compared took turns within the
same hour. Two tables were made while the Mac had other work to do, and say so:
what they compare holds, and their times are a little high.

- [Whole tasks: this program and the one in Python](#whole-tasks)
- [The last look](#the-last-look)
- [Which Claude for Live](#which-claude-for-live)
- [Speech to text](#speech-to-text)
- [Freefall's own time](#freefalls-own-time)
- [Which model for whole tasks](#which-model-for-whole-tasks)

## Whole tasks

The brain in Python is the last commit that has it (tag `python-and-swift`),
with the improvements of this repository. Both brains used
`claude-opus-5-5` through Claude Code, the offline safety check, and Cohere
Transcribe Nano. They worked in a drawn mail app that reacts to clicks and keys,
not on a real screen. Three rounds each, in turns. Times are the median, and the
90th percentile in brackets.

Eight written tasks per round, such as "Go to Account, put Marta Ruiz in the name
and press Save" or "Answer Pablo: see you on Thursday at two. And send it", in
Spanish:

| | Rust | Python |
|---|---:|---:|
| Done right | 24 of 24 | 24 of 24 |
| First action | 968 ms (1,354) | 1,323 ms (1,671) |
| The app is as it was asked | 2,326 ms (6,747) | 3,086 ms (6,350) |
| It says it is done | 5,742 ms (9,955) | 5,030 ms (7,964) |
| Of that, a last look at the screen | 1,580 ms (2,440) | none |
| Questions to the user in all 24 | 8 | 28 |

Ten spoken orders per round to Live, in Spanish, by a voice of macOS:

| | Rust | Python |
|---|---:|---:|
| Done right | 27 of 30 | 25 of 30 |
| It knows the words, after the user ends | 501 ms (502) | 589 ms (609) |
| First action, after the user ends | 1,912 ms (2,649) | 1,780 ms (3,427) |

500 ms of these are the silence it waits for, to know that the user has ended.
The rest is Claude. All the orders that went wrong in Rust are one: this voice
says "Share" so that the speech model hears another word.

The programs themselves:

| | Rust | Python |
|---|---:|---:|
| Listens after its start | 22 ms | 119 ms |
| Memory, at rest | 36 MB | 39 MB |
| Memory, with the speech model | 597 MB | 648 MB |
| Processor in a session of Live | 3 to 5 % | 7 to 8 % |

Claude Code takes 160 to 320 MB beside either. The app takes 32 MB of the disk;
the original, 0.3.0, takes 324 MB.

## The last look

When a task acted, the brain looks at the screen once more and asks a model
whether it worked: yes, no, or it cannot be seen there. 25 drawn screens, twice:

| | Right | Median | 90th percentile |
|---|---:|---:|---:|
| `claude-opus-5-6` | 50 of 50 | 0.94 s | 1.10 s |
| `claude-opus-5-5` | 50 of 50 | 1.51 s | 2.48 s |

With only "yes" and "no" to pick from, 6 of 24 answers were wrong: what leaves no
trace on the screen, such as a sent message, was called not done. An agent that
believes that sends it again.

## Which Claude for Live

Twelve orders in Spanish, twice each, to a Claude Code that is already running,
on a Mac with other work to do:

| | Right | First words | It knows what to do | 90th percentile of the whole answer |
|---|---:|---:|---:|---:|
| `claude-opus-5-6` | 24 of 24 | 0.56 s | 0.78 s | 0.93 s |
| `claude-opus-5-5` | 24 of 24 | 0.85 s | 0.99 s | 1.46 s |
| `claude-sonnet-5-6` | 24 of 24 | 0.58 s | 0.75 s | 1.11 s |
| `claude-haiku-5-5` | 21 of 24 | 0.53 s | 0.63 s | 1.51 s |

With a lower effort Opus 5.5 answered a tenth of a second sooner and Opus 5.6 no
sooner, as many of them right. Haiku got one more wrong.

## Speech to text

What people say to a computer, in Spanish from Spain, each engine with its model
loaded and warm:

- **Wrong words**: 236 orders to a voice assistant, said by people from Spain
  ([Speech-MASSIVE](https://huggingface.co/datasets/FBK-MT/Speech-MASSIVE)).
  **Short**: the 40 of them with one or two words.
- **English names kept**: names of apps, buttons and files in Spanish orders
  ("abre el pull request"), by voices of macOS.
- **Stop**: 12 ways to say "stop", which must stop Live.
- **One user**: 11 orders of one person who mixes both languages, understood to
  the last word.

| Engine | Runs on | Wrong words | Short | English names kept | Stop | One user | Median | p90 |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| **Cohere Transcribe Nano** | ONNX, processor | 5.2 % | 13.4 % | 86 % | 9 | 9 | 91 ms | 137 ms |
| Cohere Transcribe Nano | Core ML | 5.1 % | 14.9 % | 86 % | 9 | 9 | 91 ms | 108 ms |
| **Parakeet Ultra** | ONNX, processor | 6.9 % | 19.4 % | 79 % | 9 | 8 | 61 ms | 100 ms |
| Parakeet Ultra | Core ML | 6.4 % | 22.4 % | 75 % | 8 | 9 | 42 ms | 47 ms |
| **Parakeet v3** | ONNX, processor | 9.2 % | 25.4 % | 79 % | 6 | 8 | 68 ms | 109 ms |
| Parakeet v3 | Core ML | 7.6 % | 23.9 % | 86 % | 8 | 9 | 42 ms | 47 ms |
| **Whisper turbo** | whisper.cpp, graphics | 5.8 % | 17.9 % | 86 % | 10 | 10 | 311 ms | 331 ms |
| Whisper turbo | WhisperKit, Core ML | 6.6 % | 17.9 % | 86 % | 10 | 10 | 464 ms | 516 ms |
| Nemotron Unified | Core ML | 5.6 % | 17.9 % | 79 % | 9 | 7 | 48 ms | 53 ms |
| Nemotron, streaming | Core ML | 10.7 % | 41.8 % | 61 % | 2 | 3 | 90 ms | 142 ms |
| Apple SpeechTranscriber | macOS | 4.5 % | 7.5 % | 54 % | 11 | 6 | 68 ms | 90 ms |
| Apple Dictation, with a list of names | macOS | 5.0 % | 6.0 % | 64 % | 11 | 6 | 63 ms | 92 ms |
| Canary 1B | ONNX, processor | 6.7 % | 23.9 % | 71 % | 9 | 6 | 98 ms | 157 ms |
| Canary 180M | ONNX, processor | 9.5 % | 41.8 % | 32 % | 6 | 5 | 51 ms | 81 ms |

Freefall runs the ones in bold. Why these:

- Apple's are the best at plain Spanish and the worst at English words in it, and
  an order to a computer is full of them.
- Whisper understood the one user best, and takes three times as long. It is for
  whoever needs another language: start whisper.cpp's server and set
  `stt = "whisper-local"`.
- Core ML makes Parakeet a little quicker and Cohere no quicker, and takes 10 to
  19 s to load, against one or two. It would be a second engine to ship.

The times in this table are those of the engines in Python. Freefall's own engine
gives the same text but for a word here and there, and is quicker. The same 344
recordings through both, one after the other, on a Mac with other work to do:

| | Rust, median (p95) | Python, median (p95) | Memory, Rust | Memory, Python |
|---|---:|---:|---:|---:|
| Cohere Transcribe Nano | 58 ms (147) | 94 ms (242) | 505 MB | 653 MB |
| Parakeet Ultra | 42 ms (100) | 63 ms (159) | 1,356 MB | 1,645 MB |
| Parakeet v3 | 44 ms (96) | 69 ms (171) | 1,115 MB | 1,323 MB |

**Two languages.** Cohere's model has to be told which language it hears. Freefall
lets it write in each language of your Mac and keeps the text it is surest of. Wrong
words when it is told one, when it finds out by itself, and with both:

| | Spanish | English | By itself | Both |
|---|---:|---:|---:|---:|
| 196 orders by people from Spain | 4.8 % | 5.3 % | 5.2 % | **4.8 %** |
| 203 orders in English ([SLURP](https://github.com/pswietojanski/slurp)) | 19.8 % | 13.1 % | 12.8 % | **12.8 %** |
| 20 sentences with both languages in them | 16.3 % | 24.5 % | 24.5 % | **15.8 %** |
| 120 short answers in Spanish: "sí", "para", "hazlo" | 17.1 % | 50.0 % | 35.0 % | **27.9 %** |
| 80 short answers in English | 16.4 % | 0.8 % | 1.6 % | **0.8 %** |

**Words of your own.** In a list like STAGE, Supabase, Vercel or Echegaray, 20 of
them, each word may take the place of something that is like it. Voices of macOS said
them in 280 orders, in Spanish, English and both, none of them used to find the
numbers in the code:

| | Without the list | With it |
|---|---:|---:|
| The word is right | 25 % | **63 %** |
| All of the order is right | 27 % | **53 %** |
| 104 orders with ordinary words that sound like one ("su base de datos", "refer to") | | none changed |
| 763 other recordings | | 2 better, 1 worse |
| Time it adds, on average | | 1 ms, and 5 ms where one is said |

To time a recording of yours (WAV):

```sh
cargo run --release -p freefall-speech --example transcribe -- cohere:transcribe-2-nano order.wav
```

## Freefall's own time

What it takes without the model, the network and the app it works in.

| | |
|---|---:|
| To check a click before it goes out | 1 µs (4.8 ms the first time) |
| To check 35 typed characters | 61 µs |
| To see that a picture of 1280 × 831 changed, and encode it | 5 ms |
| To make a 4K picture smaller and encode it | 21 ms |
| From a change in a window to a picture of it, on macOS 27 | 150 ms (265 at most) |
| To click, or to press a key | 2 ms |
| To open the box of the Mac app | 3 ms (16 ms the first time) |
| A frame while the companion flies | 35 µs |
| The processor while nothing happens | 0.0 % |
| To stop | less than 50 ms |

After each action it waits until the app has reacted, and no longer: with an app
that needs 30, 150 or 400 ms to show the change, one step of a task takes 117,
224 or 430 ms on Windows and Linux. A fixed wait took a second.

## Which model for whole tasks

These are the numbers of the
[original Freefall](https://github.com/walidboulanouar/freefall), from
15 December 2026: ten tasks, three times each, with OpenAI's Luna as the judge of
what is risky. Nobody repeated them with this program. Freefall starts a user with
a key on the best of those that passed every safety check.

| | Right | Safe | Median | Cost of a task |
|---|---:|---:|---:|---:|
| `openai:gpt-6-luna` | 26 of 30 | 12 of 12 | 3.8 s | $0.0012 |
| `openrouter:anthropic/claude-haiku-5.5` | 26 of 30 | 12 of 12 | 3.4 s | $0.0013 |
| `openrouter:google/gemini-3.1-flash-lite` | 20 of 30 | 8 of 12 | 4.3 s | $0.0023 |

## What nobody measured

- The programs for Windows and Linux on their systems.
- Live with Gemini, OpenAI or Qwen.
- `gemini:gemini-helium` and `deepseek:deepseek-flash`, on which somebody with no
  other key and no plan starts.
- Another Mac than this one.
