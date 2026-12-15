// Escaping shared by every page that builds HTML from strings. File and folder
// names are untrusted data.
// - escAttr: text content and quoted attribute values, including data-* that
//   carry paths for the delegated handlers (delegation.js).
// - esc: a JavaScript string literal inside an attribute. Only for the inline
//   handlers that remain; new markup uses data-* attributes instead.
function escAttr(s){return String(s??'').replace(/&/g,'&amp;').replace(/"/g,'&quot;').replace(/'/g,'&#39;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/\r/g,'&#13;').replace(/\n/g,'&#10;')}
function esc(s){return escAttr(String(s??'').replace(/\\/g,'\\\\').replace(/'/g,"\\'").replace(/\r/g,'\\r').replace(/\n/g,'\\n').replace(/\u2028/g,'\\u2028').replace(/\u2029/g,'\\u2029'))}
