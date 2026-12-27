// Reuse the shell's rounded monochrome shapes. Never construct paths from task data.
const MissionIcons = (() => {
  const paths={
    bookmark:'M5 20V5q0-2 2-2h10q2 0 2 2v15l-7-4-7 4Z',
    board:'M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM8 8v5m4-5v8m4-8v3',
    list:'M4 6h.5M4 12h.5M4 18h.5M9 6h11M9 12h11M9 18h11',
    focus:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
    clock:'M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 6v6l4 2',
    calendar:'M6 5h12q3 0 3 3v10q0 3-3 3H6q-3 0-3-3V8q0-3 3-3M3 10h18M8 3v4m8-4v4M9 14h1m4 0h1m-6 3h1',
    checklist:'M2 6l2 2 4-4M2 16l2 2 4-4M12 6h9m-9 10h9',
    flag:'M5 21V4q4-3 8 0t7 0v10q-3 2-7 0t-8 0',
    tag:'M3 4v8l9 9 9-9-9-9H4ZM8 8h.5',
    copy:'M8 8h13v13H8ZM4 16H3V3h13v1',
    external:'M12 4H4v16h16v-8M11 13 21 3M14 3h7v7',
    archive:'M3 4h18v5H3ZM5 9v11h14V9M10 13h4',
    commit:'M2 12h5m10 0h5M17 12a5 5 0 1 0-10 0 5 5 0 1 0 10 0',
    code:'M7 6l-5 6 5 6m10-12 5 6-5 6M14 3l-4 18',
    comment:'M3 7q0-4 4-4h10q4 0 4 4v7q0 4-4 4H9l-6 3ZM8 9h8m-8 4h5',
    filter:'M3 6h18M6 12h12M10 18h4',
    undo:'M9 5 3 11l6 6M3 11h11q7 0 7 8',
    redo:'M15 5l6 6-6 6M21 11H10q-7 0-7 8',
    'star-full':'M12 2l3 6 7 1-5 5 1 7-6-3-6 3 1-7-5-5 7-1Z',
  };
  return name=>{
    if(name==='orbit') return document.getElementById('mark').innerHTML;
    const shape=Object.hasOwn(paths,name)?'<path d="'+paths[name]+'"/>':'<use href="#pi-'+name+'"/>';
    return '<svg class="ico" width="18" height="18" viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="'+
      (name==='star-full'?'currentColor':'none')+'" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">'+shape+'</svg>';
  };
})();
