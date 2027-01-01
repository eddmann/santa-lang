package donner;

import java.util.List;

/** A deferred suite of the runner. */
public record Section(String name, String attribute, int pos, boolean block,
                      List<Section> sections, int id) {}
