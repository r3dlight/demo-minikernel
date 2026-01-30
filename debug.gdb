define connect_target
    target extended-remote localhost:1337
    b SVCall
    continue
    disassemble
end

# Exécute la connexion et les commandes automatiquement
connect_target
