# Third-party material in this repository

Files that were made elsewhere and are committed here. Rust crates are listed in
`Cargo.lock` and carry their own licenses.

## Embedding model: blink-8M-int8

`crates/akash-fs/model/` holds the small language model that lets AkashOS search by
meaning without a network connection. It is compiled into the service, unchanged.

| | |
| --- | --- |
| Source | <https://huggingface.co/minishlab/blink-8M-int8> |
| Revision | `77b76fc18377f652b55eced0e361fe17f72ea71d` |
| Made by | The Minish Lab, distilled from `BAAI/bge-base-en-v1.5` (MIT) |
| License | MIT |
| Size | 8.4 MB: 30,000 word pieces, 256 dimensions, 8-bit |

| File | SHA-256 |
| --- | --- |
| `model.safetensors` | `3d6747b061a4997f761821afeb3557432d4427bd7905390ebf2da58a1d31af36` |
| `tokenizer.json` | `37cd76732f3877bd1863b9dbc209984ebd70f8361e4e322f8d06426848e0ced1` |
| `config.json` | `62ab74f172a3f39c4810a3baa0c82513b68fa5fa4efdc53fa94a8285b28447f7` |

> MIT License
>
> Copyright (c) The Minish Lab
>
> Permission is hereby granted, free of charge, to any person obtaining a copy of this
> software and associated documentation files (the "Software"), to deal in the Software
> without restriction, including without limitation the rights to use, copy, modify,
> merge, publish, distribute, sublicense, and/or sell copies of the Software, and to
> permit persons to whom the Software is furnished to do so, subject to the following
> conditions:
>
> The above copyright notice and this permission notice shall be included in all copies
> or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
> INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A
> PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT
> HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF
> CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE
> OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
