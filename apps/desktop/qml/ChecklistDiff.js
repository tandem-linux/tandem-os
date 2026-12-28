// Row IDs are not shared across apps. Align the longest common subsequence,
// preferring matching indices when duplicates allow several alignments.
function compare(localTitle, local, copyTitle, copy) {
    var n = local.length, m = copy.length, weight = Math.min(n, m) + 1
    var score = [], i, j
    for (i = n; i >= 0; --i) {
        score[i] = Array(m + 1).fill(0)
        if (i === n) continue
        for (j = m - 1; j >= 0; --j) {
            var pair = local[i] === copy[j] ? score[i+1][j+1] + weight + (i === j ? 1 : 0) : 0
            score[i][j] = Math.max(score[i+1][j], score[i][j+1], pair)
        }
    }
    var matched = Array(n).fill(-1), used = Array(m).fill(-1), reordered = false, common = 0
    i = 0
    j = 0
    while (i < n && j < m) {
        if (score[i][j] === score[i+1][j]) ++i
        else if (score[i][j] === score[i][j+1]) ++j
        else {
            matched[i] = j
            used[j] = i
            ++i
            ++j
            ++common
        }
    }
    // Only an equal pair left outside this alignment proves a reorder.
    for (i = 0; i < n; ++i) {
        if (matched[i] !== -1) continue
        for (j = 0; j < m; ++j) {
            if (used[j] !== -1 || copy[j] !== local[i]) continue
            matched[i] = j
            used[j] = i
            reordered = true
            ++common
            break
        }
    }
    var rows = []
    for (var k = 0; k < Math.max(local.length, copy.length); ++k) {
        rows.push({local:k < local.length ? local[k] : null,
                   copy:k < copy.length ? copy[k] : null,
                   inCopy:k < local.length ? matched[k] : -1,
                   inLocal:k < copy.length ? used[k] : -1})
    }
    return {localTitle:localTitle, copyTitle:copyTitle, rows:rows,
            identical:localTitle === copyTitle && local.length === common && copy.length === common && !reordered,
            localCount:local.length, copyCount:copy.length,
            localOnly:local.length - common, copyOnly:copy.length - common, reordered:reordered}
}
