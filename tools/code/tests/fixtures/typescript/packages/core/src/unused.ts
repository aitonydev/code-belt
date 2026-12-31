export function deadExport(): number { // @d:T23
  return 1;
}

export function testOnly(): number { // @d:T25
  return 3;
}

function unusedPrivate(): number { // @d:T26
  return 4;
}
