// Sortable tables — hooks into <table class="sortable"> with <thead>/<th>.
// Uses data-enhanced to skip already-wired tables on re-render.
document.querySelectorAll('table.sortable:not([data-enhanced])').forEach(function(table) {
    table.dataset.enhanced = '1';
    var headerRow = table.querySelector('thead tr');
    if (!headerRow) return;
    var ths = Array.from(headerRow.children);
    var baseText = ths.map(function(th) { return th.textContent; });

    ths.forEach(function(th, colIdx) {
        th.style.cursor = 'pointer';
        th.style.userSelect = 'none';
        th.addEventListener('click', function() {
            var tbody = table.querySelector('tbody');
            if (!tbody) return;
            var rows = Array.from(tbody.querySelectorAll('tr'));
            var asc = th.dataset.sort !== 'asc';

            // Reset all headers to original text
            ths.forEach(function(h, i) { h.dataset.sort = ''; h.textContent = baseText[i]; });
            th.dataset.sort = asc ? 'asc' : 'desc';
            th.textContent = baseText[colIdx] + (asc ? ' \u25B2' : ' \u25BC');

            rows.sort(function(a, b) {
                var aText = a.children[colIdx] ? a.children[colIdx].textContent.trim() : '';
                var bText = b.children[colIdx] ? b.children[colIdx].textContent.trim() : '';
                var aNum = parseFloat(aText);
                var bNum = parseFloat(bText);

                if (!isNaN(aNum) && !isNaN(bNum)) {
                    return asc ? aNum - bNum : bNum - aNum;
                }
                return asc ? aText.localeCompare(bText) : bText.localeCompare(aText);
            });

            rows.forEach(function(row) { tbody.appendChild(row); });
        });
    });
});
