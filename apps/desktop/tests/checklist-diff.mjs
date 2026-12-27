import assert from 'node:assert/strict'
import fs from 'node:fs'
import vm from 'node:vm'

const scope = vm.createContext({})
vm.runInContext(fs.readFileSync(new URL('../qml/ChecklistDiff.js', import.meta.url), 'utf8'), scope)
function diff(local, copy, title = '行程') {
    const result = scope.compare('行程', Object.freeze(local), title, Object.freeze(copy))
    const rows = Array.from(result.rows)
    for (const [name, list] of [['local', local], ['copy', copy]]) {
        assert.deepEqual(rows.map(row => row[name]).filter(t => t !== null), list)
    }
    for (const [index, row] of rows.entries()) {
        if (row.inCopy >= 0) {
            assert.equal(rows[row.inCopy].inLocal, index)
            assert.equal(rows[row.inCopy].copy, row.local)
        }
        if (row.inLocal >= 0) assert.equal(rows[row.inLocal].inCopy, index)
    }
    return [result.identical, result.localOnly, result.copyOnly, result.reordered]
}

assert.deepEqual(diff(['甲','乙'], ['甲','乙']), [true, 0, 0, false])
assert.deepEqual(diff(['甲'], ['甲'], '新标题'), [false, 0, 0, false])
assert.deepEqual(diff(['甲','乙'], ['甲','丙']), [false, 1, 1, false])
assert.deepEqual(diff(['甲','甲','乙'], ['甲','乙','甲']), [false, 0, 0, true])
assert.deepEqual(diff(['甲','甲','乙'], ['乙','乙','甲']), [false, 1, 1, true])
assert.deepEqual(diff(['甲','乙','甲'], ['乙','甲']), [false, 1, 0, false])
const duplicate = scope.compare('原题', ['甲','乙'], '原题', ['乙','乙'])
assert.equal(duplicate.rows[0].inLocal, -1)
assert.equal(duplicate.rows[1].inCopy, 1)
assert.deepEqual(diff(['甲','乙'], ['丙','甲','乙']), [false, 0, 1, false])
assert.deepEqual(diff([], ['<b>甲</b>', '🧾']), [false, 0, 2, false])
assert.deepEqual(diff(['甲','甲','乙'], ['甲','乙']), [false, 1, 0, false])
assert.deepEqual(diff(['__proto__','constructor','a'], ['constructor','__proto__','A']), [false, 1, 1, true])
assert.deepEqual(diff(Array(150).fill('🧾'), Array(150).fill('🧾')), [true, 0, 0, false])
console.log('PASS exact title, text, duplicates, relative order and empty local checklist')
