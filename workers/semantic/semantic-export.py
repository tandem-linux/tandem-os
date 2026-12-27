#!/usr/bin/env python3
"""Prepare user-supplied, trusted, local safetensors for the optional worker.

This one-time conversion runs offline on a build machine. No Python dependencies
are needed by the actual desktop or inference worker.
"""
from argparse import ArgumentParser
from pathlib import Path
import os
import shutil
import tempfile

parser = ArgumentParser(description=__doc__)
parser.add_argument('--bge', type=Path, help='Local BAAI/bge-small-zh-v1.5 directory')
parser.add_argument('--clip', type=Path, help='Local OFA-Sys/chinese-clip-vit-base-patch16 directory')
parser.add_argument('--output', type=Path, required=True, help='New model root directory')
options = parser.parse_args()
if not (options.bge or options.clip):
    parser.error('Pass --bge, --clip, or both.')
if options.output.exists() or options.output.is_symlink() or not options.output.parent.is_dir():
    parser.error('--output must be a new directory under an existing directory.')
for source in (options.bge, options.clip):
    if not source:
        continue
    if not (source / 'config.json').is_file() or not (source / 'vocab.txt').is_file():
        parser.error('Missing local config.json or BERT vocab.txt.')
    if not any(source.glob('*.safetensors')):
        parser.error('Use local safetensors weights. No remote code or pickle weights are loaded.')

os.environ.update(HF_HUB_OFFLINE='1', TRANSFORMERS_OFFLINE='1', HF_HUB_DISABLE_TELEMETRY='1')
import torch
import onnx
from transformers import BertModel, ChineseCLIPModel

torch.set_grad_enabled(False)
torch.set_num_threads(1)


class Text(torch.nn.Module):
    def __init__(self, model, clip):
        super().__init__()
        self.model, self.clip = model, clip

    def forward(self, ids, mask, segment):
        encoder = self.model.text_model if self.clip else self.model
        hidden = encoder(input_ids=ids, attention_mask=mask,
                         token_type_ids=segment, return_dict=False)[0]
        first = hidden[:, 0, :]
        return self.model.text_projection(first) if self.clip else first


class Vision(torch.nn.Module):
    def __init__(self, model):
        super().__init__()
        self.model = model

    def forward(self, pixels):
        pool = self.model.vision_model(pixel_values=pixels, return_dict=False)[1]
        return self.model.visual_projection(pool)


def save(model, arguments, pathname, names, out, dynamic=False):
    graph = model.eval()
    options = dict(input_names=names, output_names=[out], opset_version=17,
                   do_constant_folding=True, dynamo=False)
    if dynamic:
        options['dynamic_axes'] = {name: {1: 'sequence'} for name in names}
    torch.onnx.export(graph, arguments, str(pathname), **options)
    onnx.checker.check_model(str(pathname))


def convert(source, dest, clip):
    dest.mkdir()
    cls = ChineseCLIPModel if clip else BertModel
    model, report = cls.from_pretrained(
        str(source.resolve()), local_files_only=True, use_safetensors=True,
        output_loading_info=True, attn_implementation='eager')
    missing = [k for k in report['missing_keys'] if '.pooler.' not in '.'+k]
    if missing or report.get('mismatched_keys'):
        raise ValueError('The checkpoint is missing weights required by this encoder.')
    model.float().eval()
    shutil.copyfile(source / 'vocab.txt', dest / 'vocab.txt')
    ids = torch.tensor([[101, 102]])
    save(Text(model, clip), (ids, torch.ones_like(ids), torch.zeros_like(ids)),
         dest / ('text.onnx' if clip else 'model.onnx'),
         ['input_ids', 'attention_mask', 'token_type_ids'],
         'text_embeds' if clip else 'sentence_embedding', dynamic=True)
    if clip:
        if model.config.vision_config.image_size != 224:
            raise ValueError('This worker expects 224×224 pixel inputs.')
        save(Vision(model), (torch.zeros((1, 3, 224, 224)),),
             dest / 'vision.onnx', ['pixel_values'], 'image_embeds')


with tempfile.TemporaryDirectory(dir=options.output.parent, prefix='.tandem-export-') as work:
    root = Path(work) / 'models'
    root.mkdir()
    if options.bge:
        convert(options.bge, root / 'text', False)
    if options.clip:
        convert(options.clip, root / 'image', True)
    # Create exclusively so a concurrent export cannot replace existing files.
    options.output.mkdir(mode=0o700)
    for child in root.iterdir():
        child.rename(options.output / child.name)
print('Exported and checked the selected ONNX graphs.')
