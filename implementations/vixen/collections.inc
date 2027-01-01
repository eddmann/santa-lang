// Collection construction and persistent edits.
struct Collections : Heap {
    void indexKey(V table,V key,int offset) {
        size_t slot=keyHash(key);
        size_t limit=table->v.size()-1;
        while (table[int(slot&limit)]) ++slot;
        table[int(slot&limit)]=V::number(offset);
    }
    void buildIndex(V xs) {
        int count=length(xs)/step(xs);
        if (count<12) return;
        size_t capacity=32;
        while (capacity*2/3<size_t(count)) capacity*=2;
        V table=make(Buckets,0,Values(capacity));
        for (int i=0;i<length(xs);i+=step(xs)) indexKey(table,element(xs,i),i);
        table->aux=length(xs);
        if (buckets(xs)) xs[1]=table;
        else xs->v.push_back(table);
    }
    V collection(Tag t,Values items={}) {
        auto store=make(Storage,0,move(items));
        V v=make(t,0,{store});
        v->aux=int(store->v.size());
        if (t!=List) buildIndex(v);
        return v;
    }
    V view(V v,int start,int count) {
        auto x=make(v.type(),v->id+start,v->v);
        x->aux=count;
        return x;
    }
    V slice(V v,int start,int count) {
        if (!count) return collection(v.type());
        if (v.packed()) return start==0 && count==length(v)?v:pack(v.pair()->items+start,count);
        return view(v,start,count);
    }

    // Internal nodes contain page references. A leaf records its number of
    // reference slots, so a collection of integers needs no leaf scans.
    V page(Values items) {
        V node=make(Leaf,0,move(items));
        for (V item:node->v) node->aux+=item.pointer() || item.packed();
        return node;
    }
    V repeated(V item,int n) {
        V node=page(Values(fanout,item));
        for (int shift=pageBits;shift<31 && (n-1)>>shift;shift+=pageBits) {
            node=make(Branch,shift,Values(fanout,node));
        }
        V v=make(List,0,{node});
        v->aux=n;
        return v;
    }
    V promote(V store) {
        Values level;
        const auto& items=store->v;
        for (size_t i=0;i<items.size();i+=fanout) {
            Values leaf(fanout);
            std::copy_n(items.begin()+i,std::min<size_t>(items.size()-i,fanout),leaf.begin());
            level.push_back(page(move(leaf)));
        }
        for (int shift=pageBits;level.size()>1;shift+=pageBits) {
            Values parents;
            for (size_t i=0;i<level.size();i+=fanout) {
                Values children(fanout);
                std::copy_n(level.begin()+i,std::min<size_t>(level.size()-i,fanout),children.begin());
                parents.push_back(make(Branch,shift,move(children)));
            }
            level=move(parents);
        }
        return level[0];
    }
    // Replace one position or extend at the end. No exposed page is mutated.
    // An int position needs at most six levels above the data page.
    V editPage(V root,int i,V value) {
        int shift=root->id;
        if ((i>>shift)>=fanout) shift+=pageBits;
        V result;
        V* target=&result;
        for (;shift;shift-=pageBits) {
            bool copy=root && root->id==shift;
            V branch=make(Branch,shift,copy?root->v:Values(fanout));
            if (!copy) branch[0]=root;
            *target=branch;
            target=&branch[(i>>shift)&mask];
            root=*target;
        }
        V leaf=make(Leaf,0,root?root->v:Values(fanout));
        V old=leaf[i&mask];
        leaf->aux=(root?root->aux:0)-(old.pointer() || old.packed())+
                  (value.pointer() || value.packed());
        leaf[i&mask]=value;
        *target=leaf;
        return result;
    }
    void replace(V xs,int i,V value) {
        if (xs[0]->tag==Storage) {
            if (length(xs)<128) {
                xs[0]=make(Storage,0,visible(xs));
                xs->id=0;
                data(xs)[i]=value;
                return;
            }
            xs[0]=promote(xs[0]);
        }
        xs[0]=editPage(xs[0],xs->id+i,value);
    }
    V assocList(V xs,int i,V value) {
        if (xs.packed()) {
            V copy=pack(xs.pair()->items,length(xs));
            copy.pair()->items[i]=value;
            return copy;
        }
        // Repeated forks of the same large List can reuse the promoted root.
        if (xs[0]->tag==Storage && length(xs)>=128) xs[0]=promote(xs[0]);
        V out=view(xs,0,length(xs));
        replace(out,i,value);
        return out;
    }
    void append(V xs,V value) {
        if (xs[0]->tag==Storage) data(xs).push_back(value);
        else xs[0]=editPage(xs[0],xs->id+length(xs),value);
        ++xs->aux;
        debt+=sizeof(V);
    }
    void appendEntry(V xs,V key,V value) {
        int offset=length(xs);
        append(xs,key);
        if (xs.type()==Dict) append(xs,value);
        V table=buckets(xs);
        if (!table || size_t(length(xs)/step(xs))>table->v.size()*2/3) buildIndex(xs);
        else {
            indexKey(table,key,offset);
            table->aux=length(xs);
        }
    }
    // A builder owns its contents. A merge can share its predecessor's
    // prefix, so replacing an existing value must preserve that prefix.
    void insert(V xs,V key,V value={},bool shared=false) {
        int i=findKey(xs,key);
        if (i>=0) {
            if (xs.type()==Dict) {
                if (shared) replace(xs,i+1,value);
                else data(xs)[i+1]=value;
            }
            return;
        }
        appendEntry(xs,key,value);
    }
    V merge(V a,V b) {
        if (!length(b)) return a;
        if (!length(a)) return b;
        // Only the tip may publish new offsets. Forking from an old prefix
        // gets a fresh index, even if the two value trees are independent.
        bool share=!a->id && (!buckets(a) || buckets(a)->aux==length(a)) &&
            (a[0]->tag!=Storage || data(a).size()==size_t(length(a)));
        V v=share?view(a,0,length(a)):collection(a.type(),visible(a));
        for (int i=0;i<length(b);i+=step(b))
            insert(v,element(b,i),b.type()==Dict?element(b,i+1):nil,share);
        return v;
    }
};
