// BioLang in a Flutter app: type BioLang code, run it off the UI isolate,
// and stop it if it runs too long.

import 'package:biolang/biolang.dart';
import 'package:flutter/material.dart';

void main() => runApp(const BioLangExample());

class BioLangExample extends StatelessWidget {
  const BioLangExample({super.key});

  @override
  Widget build(BuildContext context) => MaterialApp(
    title: 'BioLang',
    theme: ThemeData(colorSchemeSeed: Colors.teal),
    home: const RunPage(),
  );
}

class RunPage extends StatefulWidget {
  const RunPage({super.key});

  @override
  State<RunPage> createState() => _RunPageState();
}

class _RunPageState extends State<RunPage> {
  final _bioLang = BioLang.open();
  late final Session _session = _bioLang.session(
    onOutput: (text) => setState(() => _printed += text),
  );
  final _code = TextEditingController(
    text:
        'let seq = dna"ATGCGTACGTTAGC"\n'
        'println(f"GC: {gc_content(seq)}")\n'
        'reverse_complement(seq)',
  );
  String _printed = '';
  String _result = '';
  bool _running = false;

  Future<void> _run() async {
    setState(() {
      _running = true;
      _printed = '';
      _result = '';
    });
    String result;
    try {
      result = '${await _session.evalAsync(_code.text)}';
    } on BioLangException catch (e) {
      result = '${e.kind}: ${e.message}';
    }
    if (mounted) {
      setState(() {
        _running = false;
        _result = result;
      });
    }
  }

  @override
  void dispose() {
    _session.close();
    _code.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(title: Text('BioLang ${_bioLang.version}')),
    body: Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          TextField(
            key: const Key('code'),
            controller: _code,
            maxLines: 8,
            style: const TextStyle(fontFamily: 'monospace'),
            decoration: const InputDecoration(border: OutlineInputBorder()),
          ),
          const SizedBox(height: 12),
          Row(
            children: [
              FilledButton(
                key: const Key('run'),
                onPressed: _running ? null : _run,
                child: const Text('Run'),
              ),
              const SizedBox(width: 12),
              OutlinedButton(
                key: const Key('stop'),
                onPressed: _running ? _session.interrupt : null,
                child: const Text('Stop'),
              ),
            ],
          ),
          const SizedBox(height: 12),
          Expanded(
            child: SingleChildScrollView(
              child: SelectableText(
                key: const Key('output'),
                '$_printed${_result.isEmpty ? '' : '=> $_result'}',
                style: const TextStyle(fontFamily: 'monospace'),
              ),
            ),
          ),
        ],
      ),
    ),
  );
}
