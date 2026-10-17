#import "sakka.typ": accordion, sort-table
#import "helpers.typ": greet
#let data = yaml(bytes("title: A quiet night\nauthor: Reimu"))
= 夜の便り
#greet(data.author)
This article includes *emphasis*, a link to https://example.com,
and ordinary Unicode: 桜, café, Ελληνικά.
#data.title
#accordion("Details")[A short paragraph with a meaningful disclosure.]
#sort-table(headers: ([Command], [Description]), (
  ([`sakka build`], [Build the public site]),
  ([`sakka serve`], [Start the server]),
))
