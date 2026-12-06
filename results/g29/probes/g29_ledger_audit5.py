import pathlib
td = pathlib.Path('/media/vdb/psa-g29-survey/crates/psa-cli/tests-diag')
negs = sorted(p.stem[4:] for p in (td / 'cases').glob('neg_*.psa'))
cover = {}
for df in ['cases.txt', 'desugar_cases.txt', 'corpus_cases.txt', 'runtime_cases.txt', 'explain_cases.txt']:
    txt = (td / df).read_text()
    for n in negs:
        if n in txt:
            cover.setdefault(n, []).append(df)
rt = (td / 'run_tests.sh').read_text()
for n in negs:
    if ('neg_%s' % n) in rt:
        cover.setdefault(n, []).append('run_tests.sh-literal')
for n in negs:
    print(n, cover.get(n, ['*** UNCOVERED ***']))
print('uncovered count:', sum(1 for n in negs if n not in cover))
