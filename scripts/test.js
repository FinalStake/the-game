const anchor = require("@project-serum/anchor");
const { LAMPORTS_PER_SOL } = require("@solana/web3.js");

async function main() {
    // Setup
    anchor.setProvider(anchor.AnchorProvider.env());
    const program = anchor.workspace.SolanaSurvivor;
    const provider = program.provider;

    // PDA-uri
    const [gameRegistryPDA] = await anchor.web3.PublicKey.findProgramAddress(
        [Buffer.from("game_registry")],
        program.programId
    );

    console.log("🎮 Testing Solana Survivor Contract");
    console.log("=====================================\n");

    // 1. CREEAZĂ UN JOC DE TEST
    console.log("1️⃣ Creating a test game...");

    try {
        // Obține game count pentru a calcula următorul game PDA
        const registry = await program.account.gameRegistry.fetch(gameRegistryPDA);
        const gameId = registry.gameCount;

        const [gamePDA] = await anchor.web3.PublicKey.findProgramAddress(
            [Buffer.from("game"), gameId.toArrayLike(Buffer, "le", 8)],
            program.programId
        );

        // Parametrii jocului
        const entryFee = new anchor.BN(0.5 * LAMPORTS_PER_SOL); // 0.5 SOL
        const maxPlayers = 10;
        const startTime = new anchor.BN(Math.floor(Date.now() / 1000) + 3600); // +1 oră

        // Creează jocul
        const createTx = await program.methods
            .createGame(entryFee, maxPlayers, startTime)
            .accounts({
                game: gamePDA,
                gameRegistry: gameRegistryPDA,
                creator: provider.publicKey,
                systemProgram: anchor.web3.SystemProgram.programId,
            })
            .rpc();

        console.log("✅ Game created!");
        console.log("   Transaction:", createTx);
        console.log("   Game PDA:", gamePDA.toBase58());
        console.log("   Entry fee:", entryFee.toNumber() / LAMPORTS_PER_SOL, "SOL");
        console.log("   Max players:", maxPlayers);

        // Citește datele jocului
        const gameData = await program.account.game.fetch(gamePDA);
        console.log("\n📊 Game Data:");
        console.log("   Game ID:", gameData.gameId.toString());
        console.log("   Creator:", gameData.creator.toBase58());
        console.log("   Status:", Object.keys(gameData.status)[0]);
        console.log("   Current players:", gameData.currentPlayers);
        console.log("   Prize pool:", gameData.prizePool.toNumber() / LAMPORTS_PER_SOL, "SOL");

        // 2. LISTEAZĂ TOATE JOCURILE
        console.log("\n2️⃣ Fetching all games...");

        const allGames = await program.account.game.all();
        console.log(`\n📋 Found ${allGames.length} games total:`);

        allGames.forEach((gameAccount, index) => {
            const game = gameAccount.account;
            console.log(`\n   Game #${game.gameId.toString()}:`);
            console.log(`   - Status: ${Object.keys(game.status)[0]}`);
            console.log(`   - Players: ${game.currentPlayers}/${game.maxPlayers}`);
            console.log(`   - Entry fee: ${game.entryFee.toNumber() / LAMPORTS_PER_SOL} SOL`);
            console.log(`   - Prize pool: ${game.prizePool.toNumber() / LAMPORTS_PER_SOL} SOL`);
            console.log(`   - Start time: ${new Date(game.startTime.toNumber() * 1000).toLocaleString()}`);
        });

        console.log("\n✨ All tests completed successfully!");

    } catch (error) {
        console.error("❌ Error during testing:", error);
    }
}

main().then(
    () => process.exit(0),
    (error) => {
        console.error(error);
        process.exit(1);
    }
);
